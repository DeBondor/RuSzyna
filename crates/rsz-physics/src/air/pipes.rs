// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (UpdateBrakePressure, UpdatePipePressure, UpdateScndPipePressure)
//! The cylinders, the brake pipe and the main reservoir pipe of one vehicle in a step. What goes through the hoses comes
//! after all vehicles, in [`super::hoses`].

use rsz_brakes::flow::{min, pf};
use rsz_brakes::{BrakeStatus, DistributorInput, DistributorSounds, HandleKind, PIPE_SECTION};
use rsz_vehicle_def::fiz::AntiSlipBrake;

use super::controls::{ep_brake_control_powered, switch_ep_brake};
use super::state::TrainPipe;
use super::{pipe_section, spring, valves};
use crate::event::VehicleSound;
use crate::fleet::Turn;

/// Below nothing there is no air \[bar over the air around\].
const VACUUM: f64 = -1.0;
/// Over how long the rate of the pressure in the cylinders is averaged \[s\].
const RATE_TIME: f64 = 1.0;

impl TrainPipe {
    /// The flows of the step go in, and the pressure is taken anew.
    pub(super) fn settle(&mut self) {
        self.reservoir.act();
        self.pressure = self.reservoir.pressure();
    }

    /// The leaks of the pipe, of one with some air in it only.
    fn leak(&mut self, rate: f64, dt: f64) {
        if self.pressure > 1.0 {
            self.reservoir.flow(-self.pressure * rate * dt);
            self.reservoir.act();
        }
    }

    /// Keeps the pressure from falling under that of nothing.
    fn hold_over_vacuum(&mut self) {
        if self.pressure < VACUUM {
            self.pressure = VACUUM;
            self.reservoir.fill(VACUUM);
            self.reservoir.act();
        }
    }
}

/// The leaks of the brake, and the pressure in its cylinders as the step before left it (`UpdateBrakePressure`).
pub fn update_brake_pressure(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let brakes = &mut own.state.air.brakes;
    brakes.independent_flow = 0.0;
    brakes.brake_flow = 0.0;
    brakes
        .distributor
        .leak(dt * own.definition.fiz.air.leak_rate * 0.25);

    let before = brakes.cylinder_pressure;
    brakes.cylinder_pressure = brakes.distributor.base().cylinder_pressure();
    if dt > 0.0 {
        // averaged: the valves move the cylinders in pulses, quicker than that within a single step
        let rate = (brakes.cylinder_pressure - before).abs() / dt;
        brakes.cylinder_pressure_rate += (rate - brakes.cylinder_pressure_rate) * min(1.0, dt / RATE_TIME);
        if brakes.cylinder_pressure_rate < f64::MIN_POSITIVE {
            // it fades for ever, and after some minutes in numbers so small that the processor takes a hundred times as long for each
            brakes.cylinder_pressure_rate = 0.0;
        }
    }
    brakes.reservoir_air = brakes.distributor.base().auxiliary_pressure();
}

/// The brake pipe of the vehicle: its leaks, the driver's valve and the emergency brake, the distributor
/// (`UpdatePipePressure`). The exchange with the neighbours waits for [`super::exchange_through_hoses`].
pub fn update_pipe_pressure(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let config = &own.definition.fiz;
    let pipe = &mut own.state.air.brake_pipe;
    pipe.leak(config.air.leak_rate, dt);
    pipe.pressure = pipe.reservoir.pressure();
    own.state.air.brakes.handle_flow = 0.0;

    if config.brakes.handle_positions > 1 {
        valves::update_local_brake_valve(turn, dt);
        valves::update_main_valve(turn, dt);
    }
    valves::update_emergency_valve(turn, dt);

    let own = turn.own();
    let definition = own.definition;
    let air = &mut own.state.air;
    let pipe = &mut air.brake_pipe;
    pipe.reservoir.flow(-air.brakes.handle_flow);
    pipe.reservoir.flow(-pipe.pressure * 0.001 * dt);
    air.brakes.handle_flow /= definition.length() * pipe_section(definition) * 20.0;
    air.brakes.control_reservoir_pressure = air.brakes.distributor.base().chamber_pressure();

    valves::update_distributor_settings(turn);
    work_ep_brake(turn);

    let own = turn.own();
    let speed = own.state.body.speed;
    let wheels = &own.state.body.wheels;
    let (slipping, slowing_down) = (wheels.slipping && speed > 1.0, wheels.acceleration < -0.01);
    let air = &mut own.state.air;
    let (pipe, brakes) = (&mut air.brake_pipe, &mut air.brakes);
    pipe.settle();
    let cut_out = brakes.distributor.base().status.contains(BrakeStatus::CUT_OUT);
    let joined = if cut_out { 0.0 } else { 1.0 };
    let flow = brakes.distributor.step(&DistributorInput {
        pipe: joined * pipe.pressure,
        dt,
        speed,
    });
    pipe.reservoir.flow(joined * flow);
    pipe.couplers_pending = true;

    if own.definition.fiz.brakes.anti_slip == AntiSlipBrake::Present {
        // it releases in a slip, and holds the filling back too while the wheels still slow down
        let base = brakes.distributor.base_mut();
        base.set_anti_slip(slipping && slowing_down, slipping);
    }
    brakes.pipe_flow = 0.0;

    pipe.settle();
    brakes.handle_flow /= 100.0 * dt; // by the time, for its hiss
    pipe.hold_over_vacuum();
    air.supply.compressed_volume = clamp_empty(air.supply.compressed_volume);
    let sounds = brakes.distributor.base_mut().take_sounds();
    if sounds.contains(DistributorSounds::ACCELERATOR) {
        turn.sound(VehicleSound::BrakeAccelerator);
    }
}

/// The electropneumatic brake of the handles which have one worked by contacts.
fn work_ep_brake(turn: &mut Turn<'_, '_>) {
    let state = turn.state();
    if state.cab.occupied == 0 {
        return;
    }
    match turn.definition().brakes.handle {
        HandleKind::FVel6 | HandleKind::FVE408 => valves::update_ep_brake(turn),
        HandleKind::St113 if state.air.brakes.ep_force.abs() > 0.001 && !ep_brake_control_powered(state) => {
            // the one switched on with a button drops out with the supply of its control
            let _ = switch_ep_brake(turn, false);
        }
        _ => {}
    }
}

/// No air below nothing (`AirSupply::ClampEmpty`).
fn clamp_empty(volume: f64) -> f64 {
    if volume < 0.0 { 0.0 } else { volume }
}

/// The main reservoir pipe of the vehicle: its leaks, the spring brake, the filling of the auxiliary reservoir and the main
/// reservoir, and what only the newer original has (feat/36wea-physics): the air a vehicle hauled dead gets from the brake pipe, and
/// the air springs (`UpdateScndPipePressure`). The exchange with the neighbours waits for [`super::exchange_through_hoses`].
pub fn update_scnd_pipe_pressure(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let config = &own.definition.fiz.air;
    let air = &mut own.state.air;
    air.main_pipe.leak(config.leak_rate, dt);

    spring::update_spring_brake(
        &own.definition.fiz.brakes.spring,
        &mut air.brakes,
        &mut air.main_pipe,
    );

    let pipe = &mut air.main_pipe;
    pipe.reservoir
        .flow(air.brakes.distributor.main_pipe_flow(pipe.pressure, dt));
    if config.main_reservoir_volume > 0.0 {
        // both ways: a locomotive hauled cold is filled through the pipe
        let volume = pf(air.supply.main_reservoir_pressure, pipe.pressure, PIPE_SECTION) * dt;
        air.supply.compressed_volume += volume / 1000.0;
        pipe.reservoir.flow(-volume);
    }
    if own.state.cab.pullee_mode && config.haul_supply > 0.0 && air.brake_pipe.pressure > pipe.pressure {
        // through a cock and a check valve
        let volume = pf(air.brake_pipe.pressure, pipe.pressure, config.haul_supply) * dt;
        air.brake_pipe.reservoir.flow(volume);
        pipe.reservoir.flow(-volume);
    }
    let springs = &config.suspension;
    if springs.volume > 0.0 {
        // they take air over their pressure only, and give none back
        let pressure = air.suspension_air / springs.volume;
        if pipe.pressure > springs.min_pressure && pipe.pressure > pressure {
            let volume = pf(pressure, pipe.pressure, springs.valve_area) * dt;
            air.suspension_air += volume;
            pipe.reservoir.flow(-volume);
        }
    }
    pipe.couplers_pending = true;
    pipe.settle();
    pipe.hold_over_vacuum();
}
