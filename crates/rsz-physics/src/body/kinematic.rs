// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (coupledLine, change_train_velocity, SetConsistMotionKinematic, KinematicMovement, SettleConsistBrakes)
//! A train moved as one: a derailment which changes the speed of the whole of it, and the trains far from everybody, which
//! go without their forces (`physics.lod`).

use std::f64::consts::PI;

use rsz_core::{End, VehicleId};

use crate::air;
use crate::commands::relay::run_internal_command;
use crate::doors;
use crate::fleet::Turn;
use crate::types::{CouplingSet, facing_sign};

/// The vehicles coupled to this one in a line, this one first, each with the direction of its axis to the axis of this one:
/// 1 the same, -1 turned round (`coupledLine`).
pub fn coupled_line(turn: &Turn<'_, '_>) -> Vec<(VehicleId, f64)> {
    let mut train = vec![(turn.id(), 1.0)];
    // the line grows as it is gone along
    let mut next = 0;
    while let Some(&(id, direction)) = train.get(next) {
        next += 1;
        let Some(vehicle) = turn.other(id) else { continue };
        for end in End::BOTH {
            let coupler = &vehicle.state.couplers[end];
            let Some(coupled) = coupler.coupled else { continue };
            if coupler.couplings.is_none() || train.iter().any(|(other, _)| *other == coupled.vehicle) {
                continue;
            }
            train.push((coupled.vehicle, direction * facing_sign(end, coupled.end)));
        }
    }
    train
}

/// The speed of the vehicles coupled to this one changes \[m/s\], along the axis of this one, which keeps its own
/// (`change_train_velocity`).
pub fn change_train_velocity(turn: &mut Turn<'_, '_>, change: f64) {
    for (id, direction) in coupled_line(turn).into_iter().skip(1) {
        turn.on(id, |other| other.state_mut().body.velocity += change * direction);
    }
}

/// The whole train goes with a speed \[m/s\] and an acceleration \[m/s2\] along the axis of this vehicle
/// (`SetConsistMotionKinematic`).
pub fn set_consist_motion(turn: &mut Turn<'_, '_>, speed: f64, acceleration: f64) {
    for (id, direction) in coupled_line(turn) {
        turn.on(id, |other| {
            let own = other.own();
            let body = &mut own.state.body;
            body.velocity = speed * direction;
            body.acceleration = acceleration * direction;
            body.smooth_acceleration = body.acceleration;
            body.lateral = 0.0;
            body.speed = speed.abs() * 3.6;
            body.wheels.revolutions = body.velocity / PI / own.definition.wheel_diameter();
        });
    }
}

/// A step of a vehicle which goes without its forces: the distance \[m\] by its speed, the commands along the train and the
/// doors at the stops (`KinematicMovement`).
pub fn kinematic_movement(turn: &mut Turn<'_, '_>, dt: f64) -> f64 {
    let state = turn.state_mut();
    let distance = state.body.velocity * dt;
    state.body.distance += distance.abs() / 1000.0;
    state.cab.odometer.run(distance);
    if !state.load.exchange.is_none() {
        state.load.since_change += dt;
    }
    run_internal_command(turn);
    doors::update_doors(turn, dt);
    distance
}

/// The air of the whole train steps till its brakes are settled, two minutes at most, as a train which went without its
/// forces gets them back (`SettleConsistBrakes`).
pub fn settle_consist_brakes(turn: &mut Turn<'_, '_>) {
    const STEP: f64 = 0.01; // [s], as the physics steps
    const STEPS_PER_CHECK: usize = 100;
    const MOST_CHECKS: usize = 120;
    const TOLERANCE: f64 = 0.01; // [bar] in a second
    let train: Vec<VehicleId> = coupled_line(turn).into_iter().map(|(id, _)| id).collect();
    let pressures = |turn: &Turn<'_, '_>| -> Vec<f64> {
        let air = train
            .iter()
            .filter_map(|id| turn.other(*id))
            .map(|vehicle| &vehicle.state.air);
        air.flat_map(|air| [air.brake_pipe.pressure, air.brakes.cylinder_pressure])
            .collect()
    };
    let mut previous = pressures(turn);
    for _ in 0..MOST_CHECKS {
        for _ in 0..STEPS_PER_CHECK {
            step_air(turn, &train, STEP);
        }
        let current = pressures(turn);
        let settled = current
            .iter()
            .zip(&previous)
            .all(|(now, before)| (now - before).abs() <= TOLERANCE);
        previous = current;
        if settled {
            break;
        }
    }
}

/// The air of a step, as the full step and the exchange through the hoses after it have it. The driver's valve gets the
/// average pressure in the brake pipe of the train.
fn step_air(turn: &mut Turn<'_, '_>, train: &[VehicleId], dt: f64) {
    let mut pipe = 0.0;
    let mut length = 0.0;
    for vehicle in train.iter().filter_map(|id| turn.other(*id)) {
        pipe += vehicle.state.air.brake_pipe.pressure * vehicle.definition().length();
        length += vehicle.definition().length();
    }
    if length > 0.0 {
        turn.state_mut().air.brakes.equivalent_pipe_pressure = pipe / length;
    }
    for id in train {
        turn.on(*id, |other| {
            air::update_main_reservoir_pressure(other);
            air::update_brake_pressure(other, dt);
            air::update_pipe_pressure(other, dt);
            air::update_scnd_pipe_pressure(other, dt);
        });
    }
    // in the order of the coupled train, not of the ids
    air::exchange_through_hoses_along(turn, train, dt);
}
