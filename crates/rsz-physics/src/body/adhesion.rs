// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (UpdateVehicleSlip, LimitForcesToWheels, UpdateWheelsetAdhesion, Adhesive, ComputeRotatingWheel), physics/components/traction.cpp (v2n)
//! What the rails take of the forces at the wheels, and the wheels which slip.

use std::f64::consts::PI;

use rsz_dynamics::adhesion::{AdhesionConfig, AdhesionInput, ForceShares};
use rsz_dynamics::weather::sanded;

use crate::definition::VehicleDefinition;
use crate::event::Event;
use crate::fleet::Turn;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::traction::circuits::CircuitView;
use crate::types::{Damage, chance, sign};

/// How far the friction falls in a slip.
const SLIDING_SHARE: f64 = 0.25;
/// How fast it falls with the slip \[m/s\].
const SLIP_FACTOR: f64 = 0.33;
/// How much the sand helps on a dry rail.
const SAND_FACTOR: f64 = 1.25;
/// A slip up to this is the usual creep, which takes no adhesion \[m/s\].
const CREEP: f64 = 0.25;
/// The flats grow by the force on an axle and the speed \[mm2 per N km/h and step\].
const FLAT_RATE: f64 = 0.000_002;

/// The revolutions of the wheels \[1/s\], by the speed unless they slip (`v2n`). A slip may wear them.
pub fn wheel_revolutions(turn: &mut Turn<'_, '_>) -> f64 {
    const WEARS_FROM: f64 = 0.5; // [1/s]
    let state = turn.state();
    let rolling = state.body.velocity / (PI * turn.definition().wheel_diameter());
    let revolutions = state.body.wheels.revolutions;
    if !state.body.wheels.slipping {
        return rolling;
    }
    let slip = rolling - revolutions;
    let wear = if slip > WEARS_FROM && turn.chance(slip, WEARS_FROM, chance::SLIP_DAMAGE) {
        // the wheels stand behind: flats
        Some(Damage::WHEEL_WEAR)
    } else if slip < -WEARS_FROM && turn.chance(-slip, WEARS_FROM, chance::SLIP_DAMAGE) {
        // they spin: the tyres wear
        Some(Damage::THIN_WHEEL)
    } else {
        None
    };
    if let Some(wear) = wear
        && turn.state_mut().body.damage.insert(wear)
    {
        turn.emit(Event::OutOfTheOrdinary);
    }
    revolutions
}

/// The adhesion the wheels have, as a share of the weight, for a friction of the track (`Adhesive`). It takes the natural
/// creep and the sand into account.
pub fn adhesive(
    definition: &VehicleDefinition,
    state: &VehicleState,
    settings: &Settings,
    friction: f64,
) -> f64 {
    let rim = rim_of(definition, state.body.wheels.revolutions);
    let slip = ((state.body.velocity - rim).abs() - CREEP).max(0.0);
    let rim = rim.abs();
    let sand = if state.body.sand.dosing {
        let weather = &settings.weather;
        let dry = state.body.track.friction_dry;
        // the sand gives a share more on a dry rail, and on a slippery one at least a share of the dry one
        if weather.enabled && weather.adhesion && dry > 0.0 {
            sanded(weather, friction, dry, SAND_FACTOR)
        } else {
            SAND_FACTOR
        }
    } else {
        1.0
    };
    friction * (28.0 + rim) / (14.0 + rim) * (sand - (1.0 - SLIDING_SHARE) * (slip / (slip + SLIP_FACTOR)))
}

/// The speed of the rims at so many revolutions \[m/s\].
fn rim_of(definition: &VehicleDefinition, revolutions: f64) -> f64 {
    revolutions * PI * definition.wheel_diameter()
}

/// The revolutions of slipping wheels after a step, under a force at their rims (`ComputeRotatingWheel`).
fn rotating_wheel(
    definition: &VehicleDefinition,
    velocity: f64,
    force: f64,
    dt: f64,
    revolutions: f64,
) -> f64 {
    if revolutions == 0.0 && force * sign(velocity) < 0.0 {
        return 0.0;
    }
    let change = force * definition.wheel_diameter() / (2.0 * definition.fiz.wheels.inertia);
    let new = revolutions + change * dt;
    if new * revolutions <= 0.0 && change * revolutions < 0.0 {
        0.0
    } else {
        new
    }
}

/// The tractive and the braking force held to what the rails take, `held`, the share of each as it was
/// (`LimitForcesToWheels`).
fn limit_forces_to_wheels(state: &mut VehicleState, held: f64) {
    let way = sign(state.body.velocity);
    let forces = &mut state.body.forces;
    if held * way > 0.0 {
        forces.driving = held + forces.braking * way;
    } else if forces.driving * way > 0.0 {
        forces.braking = forces.driving * way - held * way;
    } else {
        let asked = forces.driving - forces.braking * way;
        let factor = if asked != 0.0 { held / asked } else { 1.0 };
        forces.braking *= factor;
        forces.driving *= factor;
    }
}

/// The flats grow on wheels which stand.
fn wear_flats(definition: &VehicleDefinition, state: &mut VehicleState, held: f64) {
    let axles = f64::from(definition.fiz.wheels.axles);
    let wheels = &mut state.body.wheels;
    wheels.flat = (wheels.flat * wheels.flat + held.abs() / axles * state.body.speed * FLAT_RATE).sqrt();
}

/// The slip of the vehicle, by each wheelset with `AdhesionModel=Polach`, otherwise of the vehicle as a whole. The tractive
/// and the braking force are held to what the rails take.
pub fn update_slip(definition: &VehicleDefinition, state: &mut VehicleState, settings: &Settings, dt: f64) {
    match &definition.adhesion {
        Some(config) if definition.fiz.wheels.axles > 0 => update_wheelsets(definition, config, state, dt),
        _ => update_vehicle_slip(definition, state, settings, dt),
    }
}

/// The wheels of the vehicle slipping as a whole (`UpdateVehicleSlip`).
fn update_vehicle_slip(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    settings: &Settings,
    dt: f64,
) {
    let velocity = state.body.velocity;
    let speed = state.body.speed;
    let rolling = velocity / PI / definition.wheel_diameter();
    let weight = state.body.mass.weight;
    // the adhesion goes by the revolutions, so it is taken anew wherever the original does
    let friction = state.body.track.friction;
    let taken = |state: &VehicleState| weight * adhesive(definition, state, settings, friction);
    let wheels_ahead = |revolutions: f64| sign(rim_of(definition, revolutions) - velocity);

    let forces = &state.body.forces;
    let asked = forces.driving - forces.braking * sign(velocity);
    // a braked standing vehicle doesn't slip, whatever force its brakes have
    if speed > 0.1 && asked.abs() > taken(state) {
        state.body.wheels.slipping = true;
    }
    if state.body.wheels.slipping
        && speed < 0.1
        && (rim_of(definition, state.body.wheels.revolutions) - velocity).abs() < 0.1 / 3.6
    {
        // locked wheels never pass the test below once the vehicle stops, and a skidding vehicle keeps its braking force
        // held by the sliding adhesion, so the rest of the train could push it around
        state.body.wheels.slipping = false;
        state.body.wheels.revolutions = rolling;
    }
    if !state.body.wheels.slipping {
        return;
    }
    let revolutions = state.body.wheels.revolutions;
    let ahead = wheels_ahead(revolutions);
    let turned = rotating_wheel(
        definition,
        velocity,
        asked - ahead * taken(state),
        dt,
        revolutions,
    );
    if ahead * wheels_ahead(turned) < 0.0 {
        // the slip is over. the revolutions stay as they are till the next step, as in the original
        state.body.wheels.slipping = false;
        return;
    }
    let held = wheels_ahead(turned) * taken(state);
    limit_forces_to_wheels(state, held);
    if revolutions.abs() < 0.1 {
        wear_flats(definition, state, held);
    }
    state.body.wheels.revolutions = turned;
}

/// Each wheelset by the law of Polach (`UpdateWheelsetAdhesion`). While none slips the forces stay as asked, the reduced
/// mass of the vehicle carrying the wheelsets along.
fn update_wheelsets(
    definition: &VehicleDefinition,
    config: &AdhesionConfig,
    state: &mut VehicleState,
    dt: f64,
) {
    let wheels = &definition.fiz.wheels;
    // the shares of the motors count only while the circuit gives the force, one for each wheelset
    let in_charge = CircuitView::in_charge(definition, state).is_some();
    let body = &mut state.body;
    let mut rail = config.rail(body.track.friction, body.sand.dosing);
    rail.mu0 *= config.speed_factor(body.velocity);
    let shares = &state.traction.force_shares;
    let input = AdhesionInput {
        speed: body.velocity,
        radius: 0.5 * definition.wheel_diameter(),
        inertia: wheels.inertia / f64::from(wheels.axles),
        weight: body.mass.weight,
        wheelsets: usize::try_from(wheels.axles).unwrap_or(0),
        powered: usize::try_from(state.controllers.disconnector.powered_axles).unwrap_or(0),
        tractive_force: body.forces.driving,
        brake_force: body.forces.braking,
        rail,
        dt,
        pivot_base: wheels.bogie_distance,
        bogie_base: wheels.bogie_axle_distance,
        force_shares: (shares.given && in_charge).then_some(ForceShares {
            shares: &shares.shares[..usize::try_from(wheels.axles)
                .unwrap_or(0)
                .min(shares.shares.len())],
            divisor: shares.divisor,
        }),
    };
    let held = body.wheels.wheelsets.update(config, &input);
    body.wheels.slipping = body.wheels.wheelsets.is_slipping();
    if !body.wheels.slipping {
        return;
    }
    limit_forces_to_wheels(state, held);
    let rim = state.body.wheels.wheelsets.rim_speed(state.body.velocity);
    if rim.abs() < rim_of(definition, 0.1) {
        wear_flats(definition, state, held);
    }
    state.body.wheels.revolutions = rim / (PI * definition.wheel_diameter());
}
