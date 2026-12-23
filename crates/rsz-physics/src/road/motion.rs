// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/roadsimple.cpp
//! The light model of a road vehicle the driver of the program drives with nobody in it: [`rsz_dynamics::road_motion`] with the
//! slope and the resistance of the vehicle, in the place of its forces, circuits and brakes.
//!
//! Its engine, brakes and circuits stay as they were when it went over to the light model, with the controllers where its driver
//! put them since. Back to the forces it goes on from the speed and the acceleration the light model left it with.

use std::f64::consts::PI;

use glam::DVec3;
use rsz_core::{End, GRAVITY};
use rsz_dynamics::road_motion::{Demand, Limits, acceleration};
use rsz_vehicle_def::fiz::EngineKind;

use crate::body::resistance::{friction_force, snow_force, weather_drag_force};
use crate::commands::CommandResult;
use crate::commands::relay::run_internal_command;
use crate::fleet::Turn;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::{doors, electrics};

/// The speed under which nothing resists \[m/s\].
const ROLLING: f64 = 0.01;

/// The sign of the way along the axis of the vehicle its driver goes; with none asked, the way it goes, if it does
/// (`roadSimpleWay`).
fn way(state: &VehicleState) -> f64 {
    match state.road.way {
        0 if state.body.velocity < 0.0 => -1.0,
        0 => 1.0,
        way => f64::from(way),
    }
}

/// What the slope, the resistance of the rolling, the air and the snow, and the wind give the vehicle along its way \[m/s2\]
/// (`roadSimpleOutside`).
fn outside(state: &VehicleState, settings: &Settings, way: f64) -> f64 {
    let body = &state.body;
    if body.mass.total <= 0.0 {
        return 0.0;
    }
    let mut force = body.mass.weight * body.shape.slope + weather_drag_force(state, settings);
    if body.velocity * way > ROLLING {
        force -= way * (friction_force(state) + snow_force(state));
    }
    force * way / body.mass.total
}

/// The acceleration of the light model in the step, in the place of all the forces: from what the driver asks for, the slope and
/// the resistance. The forces are what it gives, for whatever reads them; none between this vehicle and others, as it goes alone.
pub fn simple_forces(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let state = own.state;
    state.body.speed = state.body.velocity.abs() * 3.6;
    state.body.since_switching += dt;
    let way = way(state);
    let outside = outside(state, own.settings, way);
    let road = &mut state.road;
    road.acceleration =
        acceleration(state.body.velocity * way, &road.demand, &road.limits, dt, outside) * way;
    let forces = &mut state.body.forces;
    forces.resisting = 0.0;
    forces.driving = road.acceleration * state.body.mass.total;
    forces.total = forces.driving;
    for end in End::BOTH {
        let coupler = &mut state.couplers[end];
        coupler.hit_handled = false;
        coupler.hit_force = 0.0;
        coupler.hit_duration = 0.0;
        coupler.since_crush += dt;
        coupler.closing = 0.0;
        coupler.force = 0.0;
        coupler.contact.reset();
    }
}

/// The movement of the light model \[m\], in the place of the movement by the forces: the speed changed by the acceleration of
/// [`simple_forces`], the distance, and of everything else in the vehicle what a road vehicle going alone needs: the commands,
/// the doors and the lights of its compartments.
pub fn simple_movement(turn: &mut Turn<'_, '_>, dt: f64, location: DVec3) -> f64 {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let way = way(state);
    let gauge = definition.gauge();
    let body = &mut state.body;
    body.location = location;
    if body.step_distance == 0.0 {
        let before = body.velocity;
        let gained = state.road.acceleration;
        // the acceleration takes it to a stand at the most, not back
        body.velocity = way * ((before + gained * dt) * way).max(0.0);
        body.acceleration = gained;
        body.smooth_acceleration = gained;
        // the bank of the road counts too
        let curve = if body.shape.radius.abs() > 0.01 {
            body.velocity * body.velocity / body.shape.radius
        } else {
            0.0
        };
        body.lateral = curve + GRAVITY * body.shape.superelevation / gauge;
        body.vertical = 0.0;
        body.step_distance = (before + body.velocity) * 0.5 * dt;
        state.derailment.distance = 0.0;
    }
    body.speed = body.velocity.abs() * 3.6;
    body.wheels.revolutions = body.velocity / PI / f64::from(definition.fiz.wheels.diameter);

    let covered = std::mem::take(&mut body.step_distance);
    // a vehicle driven by a hand goes only with somebody in it
    let distance = if definition.engine() == EngineKind::WheelsDriven {
        covered * f64::from(state.cab.active)
    } else {
        covered
    };
    body.distance += covered.abs() / 1000.0;
    state.cab.odometer.run(covered);

    if !state.load.exchange.is_none() {
        state.load.since_change += dt;
    }
    run_internal_command(turn);
    doors::update_doors(turn, dt);
    electrics::lights_check(turn, dt);
    distance
}

/// [`crate::VehicleCommand::SetRoadSimple`]. Going over to the light model takes the limits of the vehicle with the load it has
/// now; the load doesn't change while it goes on the road.
pub fn set_road_simple(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let own = turn.own();
    let road = &mut own.state.road;
    if road.simple == on {
        return Ok(false);
    }
    road.simple = on;
    road.acceleration = 0.0;
    if on {
        road.limits = Limits::new(own.state.body.mass.total, own.definition.fiz.body.max_speed);
    }
    Ok(true)
}

/// [`crate::VehicleCommand::SetRoadDemand`].
pub fn set_road_demand(turn: &mut Turn<'_, '_>, demand: Demand, way: i32) -> CommandResult {
    if ![demand.speed, demand.acceleration]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(crate::commands::CommandError::OutOfRange(
            "demand of the driver".into(),
        ));
    }
    let road = &mut turn.state_mut().road;
    let way = way.signum();
    let changed = road.demand != demand || road.way != way;
    road.demand = demand;
    road.way = way;
    Ok(changed)
}
