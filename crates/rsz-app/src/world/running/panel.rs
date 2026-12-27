// SPDX-License-Identifier: MPL-2.0
//! What a driver has to know beside the picture: the numbers, the next thing to do, and what their own desk shows.

use rsz_brakes::HandlePosition;
use rsz_cab::guide::{Act, Advice};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_input::MotionState;
use rsz_sim::Simulation;
use rsz_vehicle_def::fiz::EimController;

use super::outside::desk_time;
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
    // the controller may be in another vehicle of a unit than the driver
    let controlled = simulation
        .driver(vehicle)
        .and_then(|driver| fleet.vehicle(driver.controlling))
        .unwrap_or(fleet.vehicle(vehicle)?);
    let (own, other) = (fleet.vehicle(vehicle)?.definition(), controlled.definition());
    let has_demand = own.fiz.control.eim_controller != EimController::Direct;
    let handle = &state.air.brakes.handle;
    let has_handle = own.fiz.brakes.handle_positions > 0;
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
        throttle_positions: if has_demand {
            [100, 0]
        } else {
            [
                other.fiz.control.main_positions,
                other.fiz.control.second_positions,
            ]
        },
        brake_positions: if own.fiz.control.universal.integrated_brake {
            Some([0.0, 100.0, 0.0])
        } else {
            let places = [HandlePosition::Min, HandlePosition::Max, HandlePosition::Running];
            has_handle.then(|| places.map(|place| handle.position(place)))
        },
        advice,
    })
}

/// Where the levers are and what the lamps show, for the devices of the player.
pub fn cab(simulation: &Simulation, vehicle: VehicleId) -> Option<CabScene> {
    let fleet = simulation.vehicles().fleet();
    let cab = &simulation.desks().get(vehicle)?.cab;
    Some(CabScene {
        controls: cab.input_state(fleet),
        desk: Some(cab.desk_state(fleet, desk_time(simulation), false)),
        motion: motion(simulation, vehicle),
    })
}

/// How the vehicle moves, for a seat which moves with it.
fn motion(simulation: &Simulation, id: VehicleId) -> Option<MotionState> {
    let pose = simulation.view().vehicle(id)?.pose;
    let state = &simulation.vehicles().fleet().vehicle(id)?.state;
    let body = &state.body;
    Some(MotionState {
        time: simulation.time(),
        position: pose.position,
        front: pose.rotation * DVec3::Z,
        up: pose.rotation * DVec3::Y,
        left: pose.rotation * DVec3::X,
        speed: body.velocity,
        forward_acceleration: body.smooth_acceleration,
        sideways_acceleration: body.lateral,
        upward_acceleration: body.vertical,
        from_rear_cab: state.cab.active < 0,
        local_axes: None,
    })
}
