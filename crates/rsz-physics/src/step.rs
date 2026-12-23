// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (ComputeTotalForce, ComputeMovement, FastComputeMovement, compute_movement_)
//! One step of one vehicle, as calls of the modules in the order of the original. The order is a part of the numbers: what
//! a function reads another one wrote before or after it in the same step.
//!
//! A step is two passes over the vehicles of a group, and the hoses after them ([`crate::fleet`]):
//!
//! 1. [`compute_total_force`] of all of them: the resistance, the motors, the brakes, the slip, the couplers.
//! 2. [`compute_movement`] in the last step of a frame, [`fast_compute_movement`] in those before it: the speed and the
//!    distance by the forces, collisions, derailments, and then [`compute_movement_shared`]: the commands, the circuits, the
//!    compressor, the brakes, the doors.

use rsz_core::{End, GRAVITY};
use rsz_dynamics::collision::ContactStep;
use rsz_dynamics::derailment::{Outcome, TrackDamage};
use rsz_vehicle_def::fiz::{AntiSlipBrake, Category, Couplings, EngineKind, TrainKind};

use crate::body::{adhesion, braking, legacy_derailed_slides, resistance, sleep};
use crate::commands::relay::run_internal_command;
use crate::controllers::positions;
use crate::couplers::force::coupler_force;
use crate::couplers::{gap_change, velocity_difference};
use crate::definition::VehicleDefinition;
use crate::event::VehicleSound;
use crate::fleet::Turn;
use crate::settings::DerailmentModel;
use crate::state::VehicleState;
use crate::types::{Damage, DerailReason, pull_sign, sign};
use crate::{air, collisions, doors, electrics, offtrack, road, security, traction};

/// The forces on a vehicle for the next movement (`ComputeTotalForce`). A vehicle at rest gets none and is not to be moved:
/// see [`crate::body::state::BodyState::awake`].
pub fn compute_total_force(turn: &mut Turn<'_, '_>, dt: f64) {
    let body = &mut turn.state_mut().body;
    body.speed = body.velocity.abs() * 3.6;
    if turn.state().road.simple {
        road::simple_forces(turn, dt);
        return;
    }
    if !sleep::decide(turn) {
        return;
    }
    let resisting = standing_resistance(turn);
    turn.state_mut().body.forces.resisting = resisting;
    let revolutions_before = turn.state().body.wheels.revolutions.abs();
    let revolutions = adhesion::wheel_revolutions(turn);
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    state.body.wheels.revolutions = revolutions;
    // the magnetic brake on the rail: its data give its force, not its pressure
    if definition.fiz.brakes.magnetic_rail_brake
        && state.air.brake_pipe.pressure < 3.0
        && state.body.speed > 45.0
        && state
            .air
            .brakes
            .delay_setting
            .contains(rsz_brakes::BrakeDelays::M)
    {
        state.body.forces.resisting += definition.fiz.brakes.track_brake_force;
    }

    state.body.since_switching += dt;
    let powered = definition.power() > 0.0;
    traction::update_engine_voltage(turn, dt);
    let pull = if powered {
        traction::traction_force(turn, dt)
    } else {
        0.0
    };

    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    // with some of the inverters off the wheels which are driven slip as if all of them were, so the force is taken for that
    // of all of them until the slip and the couplers are reckoned
    let drive = state
        .traction
        .induction
        .as_ref()
        .map(|motor| motor.inverter_ratio);
    let all_motors = drive
        .filter(|working| *working > 0.0)
        .map_or(1.0, |working| 1.0 / working);
    state.body.forces.driving = pull * all_motors;
    resistance::update_brake_weather(state, own.settings, dt);
    state.body.forces.braking = braking::brake_force(definition, state);
    adhesion::update_slip(definition, state, own.settings, dt);
    let wheels = &mut state.body.wheels;
    wheels.acceleration = (wheels.revolutions.abs() - revolutions_before) / dt;

    for end in End::BOTH {
        meet_neighbour(turn, end, dt);
    }

    let own = turn.own();
    let body = &mut own.state.body;
    body.forces.resisting += body.forces.braking;
    body.forces.driving /= all_motors;
    body.forces.driving += body.mass.weight * body.shape.slope;
    let wind = resistance::weather_drag_force(own.state, own.settings);
    let body = &mut own.state.body;
    body.forces.driving += wind;
    body.forces.total = body.forces.driving - sign(body.velocity) * body.forces.resisting;
}

/// What holds the vehicle back before its brakes do \[N\]: the resistance of a rolling one, the ground under a derailed one.
fn standing_resistance(turn: &mut Turn<'_, '_>) -> f64 {
    let state = turn.state();
    let rolling = resistance::friction_force(state) + resistance::snow_force(state);
    if !state.body.damage.has(Damage::DERAILED) {
        return rolling;
    }
    let outcome = state.derailment.outcome;
    let total = state.body.mass.total;
    if outcome != Outcome::None {
        // off the rails by the physical criteria the vehicle slides on the sleepers and the ballast, or on its side; off the
        // track on the ground, as far as it tipped over
        let friction = if state.off_track.active {
            offtrack::friction(turn)
        } else {
            outcome.sliding_friction()
        };
        return friction * (total - turn.definition().fiz.body.rotating_mass) * GRAVITY;
    }
    if legacy_derailed_slides(turn.definition(), state, turn.settings()) {
        return total * GRAVITY;
    }
    // the original stops such a vehicle at once
    rolling * 1e20
}

/// The force of the coupler at an end, and what the buffers there take in.
fn meet_neighbour(turn: &mut Turn<'_, '_>, end: End, dt: f64) {
    let closing = turn.neighbour(end).map(|other| {
        // the speeds before the step: the forces of all vehicles come before their movements
        -velocity_difference(turn.state(), end, other.state, other.end) * pull_sign(end)
    });
    let coupler = &mut turn.state_mut().couplers[end];
    // a new step: neither vehicle has seen to the hit of the pair yet
    coupler.hit_handled = false;
    coupler.hit_force = 0.0;
    coupler.hit_duration = 0.0;
    coupler.since_crush += dt;
    coupler.closing = closing.unwrap_or(0.0);
    let Some(closing) = closing else {
        coupler.force = 0.0;
        coupler.contact.reset();
        return;
    };
    let force = coupler_force(turn, end, dt);
    let state = turn.state_mut();
    state.couplers[end].force = force;
    // off the track the vehicles are apart in another direction than along the axis of this one: along it the force acts with
    // the share the gap goes by. The whole of it stays in the coupler for the motion off the track
    let off_track = state.neighbours[end].is_some_and(|neighbour| neighbour.off_track);
    let share = if off_track {
        gap_change(state, end, 1.0, 0.0) * pull_sign(end)
    } else {
        1.0
    };
    state.body.forces.driving += force * share;
    let coupler = &mut state.couplers[end];
    let compression = collisions::compression_at(coupler, end);
    coupler.contact.update(&ContactStep {
        pressed: coupler.deflection < 0.0,
        solid: coupler.collides,
        closing,
        force: compression,
        compression: (-coupler.deflection).max(0.0),
        dt,
    });
    collisions::note_meeting(turn, end, dt);
}

/// The acceleration and the speed by the forces of the step, in the way of Adams and Bashforth, and the distance. Both kinds
/// of the movement have it alike.
struct Advance {
    /// The speed before \[m/s\].
    before: f64,
    /// Derailed by the original model, which stops a vehicle at once.
    stopping: bool,
}

impl Advance {
    fn of(turn: &mut Turn<'_, '_>, dt: f64) -> Self {
        let slides = legacy_derailed_slides(turn.definition(), turn.state(), turn.settings());
        let state = turn.state_mut();
        let outcome = state.derailment.outcome;
        let body = &mut state.body;
        let forces = &body.forces;
        let previous = body.acceleration;
        // the law of Newton, smoothed by the acceleration before
        body.acceleration = lerp(previous, forces.total / body.mass.total, 0.5);
        let stopping = body.damage.has(Damage::DERAILED) && outcome == Outcome::None && !slides;
        if stopping {
            body.acceleration = -sign(body.velocity) * GRAVITY;
        }
        // stuck in the ballast: the friction holds a derailed vehicle once it stopped, until the forces on it are larger
        let stuck = (outcome != Outcome::None || slides)
            && body.velocity == 0.0
            && forces.driving.abs() <= forces.resisting.abs();
        if stuck {
            body.acceleration = 0.0;
        }
        let before = body.velocity;
        body.velocity += (3.0 * body.acceleration - previous) * dt / 2.0;
        if stuck {
            body.velocity = 0.0;
        }
        if body.velocity * before <= 0.0 && forces.resisting.abs() > forces.driving.abs() {
            // braked to a stand
            body.velocity = 0.0;
        }
        Self { before, stopping }
    }

    /// The distance of the step \[m\].
    fn distance(&self, turn: &Turn<'_, '_>, dt: f64) -> f64 {
        (3.0 * turn.state().body.velocity - self.before) * dt / 2.0
    }
}

/// Between two numbers, exactly as `std::lerp` of the library the original is built with.
fn lerp(from: f64, to: f64, share: f64) -> f64 {
    if (from <= 0.0 && to >= 0.0) || (from >= 0.0 && to <= 0.0) {
        return share * to + (1.0 - share) * from;
    }
    if share == 1.0 {
        return to;
    }
    let between = from + share * (to - from);
    if (share > 1.0) == (to > from) {
        if between < to { to } else { between }
    } else if to < between {
        to
    } else {
        between
    }
}

/// The movement of the last step of a frame (`ComputeMovement`): `dt` is the length of the step, `frame` that of the whole
/// frame \[s\]. Returns the distance along the axis of the vehicle \[m\].
///
/// It takes the track, the overhead line and the place of the vehicle over from what the world gave it for the frame.
pub fn compute_movement(turn: &mut Turn<'_, '_>, dt: f64, frame: f64) -> f64 {
    let vehicle = turn.vehicle();
    let (input, supply) = (vehicle.input, vehicle.supply);
    take_track(turn, &input.shape, &input.track, supply);
    if turn.state().road.simple {
        return road::simple_movement(turn, dt, input.position);
    }
    offset_from_track(turn);
    turn.state_mut().body.location = input.position;

    let advance = Advance::of(turn, dt);
    let gauge = turn.definition().gauge();
    let shape = &input.shape;
    let body = &mut turn.state_mut().body;
    // sideways, by the speed before the step
    let before = advance.before;
    let tilt = GRAVITY * shape.superelevation / gauge;
    body.lateral = if shape.radius.abs() > 0.01 {
        before * before / shape.radius + tilt
    } else {
        tilt
    };
    let change = (body.velocity - before) / dt;
    body.smooth_acceleration = lerp(body.smooth_acceleration, change, (dt * 3.0).clamp(0.0, 1.0));
    body.vertical = if body.vertical.abs() < 0.01 {
        0.0
    } else {
        body.vertical * 0.5
    };

    leave_track(turn, &input.track);
    let distance = advance.distance(turn, dt);
    turn.state_mut().body.step_distance = distance;
    if matches!(
        turn.settings().derailment,
        DerailmentModel::Physical | DerailmentModel::Monitor
    ) {
        // over the distance of this step and of the simpler ones of the frame before it
        let covered = turn.state().derailment.distance + distance.abs();
        collisions::check_derailment(turn, shape, &input.track, covered);
    }
    turn.state_mut().derailment.distance = 0.0;
    hit(turn, dt);
    let distance = count_distance(turn);
    compute_movement_shared(turn, dt);
    security::security_system_check(turn, frame);
    distance
}

/// The movement of a step which isn't the last one of its frame (`FastComputeMovement`). It leaves the acceleration across,
/// the derailments and the security system to the last one.
pub fn fast_compute_movement(turn: &mut Turn<'_, '_>, dt: f64) -> f64 {
    let position = turn.vehicle().input.position;
    if turn.state().road.simple {
        return road::simple_movement(turn, dt, position);
    }
    turn.state_mut().body.location = position;
    let advance = Advance::of(turn, dt);
    let body = &mut turn.state_mut().body;
    body.vertical = 0.0;
    if advance.stopping && body.speed < 1.0 {
        body.velocity = 0.0;
        body.acceleration = 0.0;
    }
    let distance = advance.distance(turn, dt);
    let state = turn.state_mut();
    state.body.step_distance = distance;
    // the criteria of a derailment go by the distance, they are checked in the step which ends the frame
    state.derailment.distance += distance.abs();
    hit(turn, dt);
    let distance = count_distance(turn);
    compute_movement_shared(turn, dt);
    distance
}

/// The track and the wire under the vehicle and over it. One off the rails keeps those it left; off the track the slope is
/// that of the ground under it.
fn take_track(
    turn: &mut Turn<'_, '_>,
    shape: &crate::input::TrackShape,
    track: &crate::input::TrackSurface,
    supply: crate::input::Catenary,
) {
    let state = turn.state_mut();
    if !state.body.damage.has(Damage::DERAILED) {
        state.body.shape = *shape;
        state.body.track = *track;
        state.body.catenary = supply;
    } else if state.off_track.active {
        state.body.shape.slope = shape.slope;
    }
}

/// How the vehicle is shown aside from its track: a ship by its load, a derailed one beside the rails.
fn offset_from_track(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let (definition, body) = (own.definition, &mut own.state.body);
    let size = &definition.fiz.body;
    if size.category == Category::Ship {
        body.offset_up = body.mass.total / (size.length * size.width * 1000.0);
    } else if definition.is_rail() && body.track.category & 1 != 0 && body.damage.has(Damage::DERAILED) {
        body.offset_up = -0.2;
        body.offset_across = sign(body.shape.radius) * 0.2;
    }
}

/// The derailments which need no forces: no rails, too fast by the original model, the wrong gauge, the wrong track.
fn leave_track(turn: &mut Turn<'_, '_>, track: &crate::input::TrackSurface) {
    let gauge = turn.definition().gauge();
    let height = turn.definition().fiz.body.height;
    if turn.definition().is_rail() {
        if track.damage.has(TrackDamage::NO_RAIL) {
            collisions::derail(turn, DerailReason::EndOfTrack);
        }
        // the original draws in every step whether the vehicle leaves the curve
        if matches!(
            turn.settings().derailment,
            DerailmentModel::Old | DerailmentModel::Monitor
        ) {
            let free_rail = f64::from(track.damage.0 & TrackDamage::FREE_RAIL.0);
            let pushed = turn.state().body.lateral / GRAVITY * (1.0 + 0.1 * free_rail);
            if turn.chance(pushed, gauge / height, 1.0) {
                collisions::derail(turn, DerailReason::TooFast);
            }
        }
        if turn.chance((track.width - gauge).abs(), gauge / 10.0, 1.0) {
            collisions::derail(turn, DerailReason::GaugeMismatch);
        }
    }
    let kind = turn.definition().category_flag();
    if i32::from(turn.state().body.track.category) & kind != kind {
        collisions::derail(turn, DerailReason::WrongTrackType);
    }
}

/// What the ends run into in the step. It changes the speed and the distance of the vehicle, and of the one it hits.
fn hit(turn: &mut Turn<'_, '_>, dt: f64) {
    for end in End::BOTH {
        if turn.state().couplers[end].collides {
            collisions::collision_detect(turn, end, dt);
        }
    }
    collisions::buffer_stop_contact(turn, dt);
    let distance = turn.state().body.step_distance.abs();
    collisions::check_pushed_off(turn, dt, distance);
}

/// Counts the distance of the step. A vehicle driven by a hand goes only with somebody in it.
fn count_distance(turn: &mut Turn<'_, '_>) -> f64 {
    let by_hand = turn.definition().engine() == EngineKind::WheelsDriven;
    let state = turn.state_mut();
    let distance = std::mem::take(&mut state.body.step_distance);
    state.body.distance += distance.abs() / 1000.0;
    state.cab.odometer.run(distance);
    if by_hand {
        distance * f64::from(state.cab.active)
    } else {
        distance
    }
}

/// Everything in the vehicle but its forces, after its movement (`compute_movement_`).
pub fn compute_movement_shared(turn: &mut Turn<'_, '_>, dt: f64) {
    let load = &mut turn.state_mut().load;
    if !load.exchange.is_none() {
        load.since_change += dt;
    }
    run_internal_command(turn);
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    overload_threshold(definition, state);
    cool_brake_resistor(definition, state, dt);
    // the master controller may be set past the commands which lock the shunts, by the driver of the program or the train
    positions::check_second_lock(definition, state);
    if traction::update_engine(turn, dt) {
        turn.sound(VehicleSound::Relay);
    }
    turn.state_mut().traction.line_current = 0.0;

    electrics::low_voltage_power_check(turn, dt);
    electrics::pantographs_check(turn, dt);
    electrics::genset_check(turn, dt);
    electrics::mains_check(turn, dt);
    traction::motor_blowers_check(turn, dt);
    electrics::converter_check(turn, dt);
    air::update_main_reservoir_pressure(turn);
    if turn.definition().fiz.air.main_reservoir_volume > 0.0 {
        air::compressor_check(turn, dt);
    }
    if turn.definition().power() > 1.0 {
        electrics::update_pantograph_volume(turn, dt);
    }
    electrics::heating_check(turn, dt);
    electrics::lights_check(turn, dt);
    air::update_brake_pressure(turn, dt);
    air::update_pipe_pressure(turn, dt);
    electrics::update_battery_voltage(turn, dt);
    air::update_scnd_pipe_pressure(turn, dt);

    unit_brake_status(turn);
    let anti_slip = turn.definition().fiz.brakes.anti_slip != AntiSlipBrake::Present;
    let brakes = &mut turn.state_mut().air.brakes;
    if brakes.anti_slip_timer > 0.8 && anti_slip {
        brakes.distributor.base_mut().set_anti_slip(false, false);
    }
    brakes.anti_slip_timer += dt;
    doors::update_doors(turn, dt);
    // the original steps an interpreter of a controller's program here, which no vehicle gives one

    for line in [
        Couplings::HIGH_VOLTAGE,
        Couplings::POWER_110V,
        Couplings::POWER_24V,
    ] {
        electrics::power_couplers_check(turn, line);
    }
    let volts_24 = electrics::trainset_voltage(turn, Couplings::POWER_24V);
    let volts_110 = electrics::trainset_voltage(turn, Couplings::POWER_110V);
    let electrics = &mut turn.state_mut().electrics;
    let own_24 = electrics.circuits.v24.voltage;
    let own_110 = electrics.circuits.v110.voltage;
    electrics::set_supply(
        &mut electrics.low_voltage,
        own_24.max(volts_24),
        own_110 > 0.0 || volts_110 > 0.0,
    );
}

/// The threshold of the overload relay of the motors follows the switch only in the positions which allow it.
fn overload_threshold(definition: &VehicleDefinition, state: &mut VehicleState) {
    let series = &definition.fiz.series;
    if definition.engine() != EngineKind::ElectricSeriesMotor
        || series.max_current_high <= series.max_current_low
    {
        return;
    }
    let position = state.controllers.main;
    let et42 = definition.train_kind() == TrainKind::Et42;
    if state.traction.high_overload_threshold {
        // in the series connection only
        let branches = usize::try_from(position)
            .ok()
            .and_then(|row| series.resistors.get(row))
            .map(|row| row.branches);
        if if et42 {
            position == 0
        } else {
            branches.unwrap_or_default() < 2
        } {
            state.traction.max_current = series.max_current_high;
        }
    } else if !et42 || position == 0 {
        state.traction.max_current = series.max_current_low;
    }
}

/// The fans of the braking resistor: on while the current into it is more than it cools by itself, and a while after.
fn cool_brake_resistor(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let dynamic = &definition.fiz.brakes.dynamic;
    let drive = state.traction.induction.as_ref().map(|motor| &motor.state);
    // a vehicle without induction motors has 0 for both in the original
    let (power, line) = drive.map_or((0.0, 0.0), |drive| (drive.electrical_power, drive.line_current));
    let into_resistor = power.abs() - line.abs();
    let brake = &mut state.air.brakes.electrodynamic;
    if into_resistor > f64::from(dynamic.passive_max_current) && line < 0.0 {
        brake.resistor_fans_timer = 0.0;
        brake.resistor_fans = true;
    } else {
        brake.resistor_fans_timer += dt;
        if brake.resistor_fans_timer > f64::from(dynamic.fans_sustain_time) {
            brake.resistor_fans = false;
        }
    }
}

/// The electrodynamic brake of a multiple unit works only with that of the vehicles its definition has it look at.
fn unit_brake_status(turn: &mut Turn<'_, '_>) {
    let looks_at = turn.definition().fiz.brakes.emu_dynamic.checked_coupler;
    for (end, bit) in [(End::Front, 1), (End::Rear, 2)] {
        if looks_at & bit == 0 || !turn.state().couplers[end].couplings.has(Couplings::CONTROL) {
            continue;
        }
        if let Some(works) = turn
            .coupled(end)
            .map(|other| other.state.air.brakes.electrodynamic.unit_works)
        {
            turn.state_mut().air.brakes.electrodynamic.unit_works &= works;
        }
    }
}
