// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/airsupply.h (AirCompressor, AirSupply::Update), physics/components/pneumatics.cpp (CompressorCheck, CompressorSwitch, ChangeCompressorPreset)
//! The compressor with its governor, its programmer and the valve which lets the main reservoir out.

use rsz_brakes::flow::pf;
use rsz_core::End;
use rsz_vehicle_def::fiz::{self, CompressorSupply, Couplings, Start};

use super::state::{AirSupply, Compressor};
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::controllers::positions;
use crate::event::{Event, VehicleSound};
use crate::fleet::Turn;
use crate::types::{FAULT_OFFSET, Scope};
use crate::{diesel, electrics};

/// The share of the air a compressor without a governor keeps when it lets the pressure over the top out.
const VENTED_WITHOUT_GOVERNOR: f64 = 0.80;
/// The same of one driven by the engine: a tiny bit, so that its sound isn't started again and again.
const VENTED_BY_ENGINE_DRIVE: f64 = 0.999;

/// What the compressor needs to know in a step (`CompressorInputs`).
#[derive(Clone, Copy, Debug, Default)]
struct Inputs {
    converter_allowed: bool,
    /// What drives it has its power: the main circuit, or the 110 V.
    power: bool,
    /// A vehicle coupled permanently has its compressor stopped by the governor.
    coupled_governor_lock: bool,
    /// The vehicle may switch something on again.
    switching_delay_passed: bool,
    /// The revolutions of the engine against the most at its position.
    engine_rpm_ratio: f64,
}

/// What the step of the compressor did (`CompressorStep`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Outcome {
    switched: bool,
    vented: bool,
}

/// How the compressor is started. One driven by the engine always is by itself, whatever the definition says: the original
/// writes that into the definition in the first step.
fn start(compressor: &fiz::Compressor) -> Start {
    if compressor.supply == CompressorSupply::Engine {
        Start::Automatic
    } else {
        compressor.start
    }
}

/// The compressor with its governor, and the valve which empties a main reservoir over its pressure (`CompressorCheck`). Only
/// called with a main reservoir.
pub fn compressor_check(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let config = &own.definition.fiz.air.compressor;
    let supply = &mut own.state.air.supply;
    if config.speed == 0.0 {
        supply.compressor.allowed = false;
        return;
    }
    select_cab(config, &mut supply.compressor, own.state.cab.active);

    let valve = &own.definition.fiz.brakes.emergency_valve;
    let open = &mut own.state.air.brakes.emergency_valve.open;
    let threshold = if *open {
        valve.off_pressure
    } else {
        valve.on_pressure
    };
    *open = supply.main_reservoir_pressure > threshold;
    if *open {
        // in single precision, as the original has it
        let volume = (pf(0.0, supply.main_reservoir_pressure, valve.area) * dt) as f32;
        supply.compressed_volume -= f64::from(volume);
    }

    let inputs = inputs(turn);
    let own = turn.own();
    let supply = &mut own.state.air.supply;
    let outcome = update(&own.definition.fiz.air, supply, &inputs, dt);
    if outcome.switched && supply.compressor.running {
        // once it is switched on, the next switching has to wait
        own.state.body.since_switching = 0.0;
    }
    if outcome.vented {
        turn.emit(Event::Sound {
            sound: VehicleSound::Relay,
            loud: true,
        });
    }
}

/// The pressures of the occupied cab, where they follow it (`SelectCab`). With a fault they stay out of reach and follow the cab
/// again once it's gone; until MaSzyna-EU07/maszyna#1347 the original wrote them over the fault, which so ended.
fn select_cab(config: &fiz::Compressor, compressor: &mut Compressor, cab: i32) {
    if !config.cab_dependent || cab == 0 || compressor.faulty {
        return;
    }
    (compressor.min_pressure, compressor.max_pressure) = if cab > 0 {
        (config.min_pressure_cab_a, config.max_pressure_cab_a)
    } else {
        (config.min_pressure_cab_b, config.max_pressure_cab_b)
    };
}

fn inputs(turn: &mut Turn<'_, '_>) -> Inputs {
    let supply = turn.definition().fiz.air.compressor.supply;
    let by_engine = supply == CompressorSupply::Engine;
    // the main circuit also for one driven by the engine, otherwise the low voltage
    let power = if by_engine || supply == CompressorSupply::MainCircuit {
        electrics::main_circuit_powered(turn)
    } else {
        turn.state().electrics.low_voltage.power_110v
    };
    let engine_rpm_ratio = if by_engine {
        diesel::engine_rpm_ratio(turn)
    } else {
        0.0
    };
    // the compressors of such a unit stop with any of them, but the original looks only at the vehicles next to this one
    let locked_there = |end: End| {
        turn.coupled(end).is_some_and(|other| {
            turn.state().couplers[end].couplings.has(Couplings::PERMANENT)
                && other.state.air.supply.compressor.governor_locked
        })
    };
    let state = turn.state();
    Inputs {
        converter_allowed: state.electrics.converter.allowed,
        power,
        coupled_governor_lock: locked_there(End::Rear) || locked_there(End::Front),
        switching_delay_passed: state.body.since_switching > positions::delays(turn.definition(), state).up,
        engine_rpm_ratio,
    }
}

/// A pressure of the governor with the fault, which moves one over 0 out of reach (`SetFault`).
fn reachable(pressure: f64, faulty: bool) -> f64 {
    if faulty && pressure > 0.0 {
        pressure - FAULT_OFFSET
    } else {
        pressure
    }
}

/// The step of the reservoir and its compressor: the leaks, then the compressor, which fills it (`AirSupply::Update`,
/// `AirCompressor::Update`).
fn update(config: &fiz::Air, supply: &mut AirSupply, inputs: &Inputs, dt: f64) -> Outcome {
    let leaked = supply.compressed_volume - dt * config.leak_rate * 0.1; // 0.001 is 1 l/s
    supply.compressed_volume = rsz_brakes::flow::max(0.0, leaked);
    supply.main_reservoir_pressure = supply.compressed_volume / config.main_reservoir_volume;

    let pressure = supply.main_reservoir_pressure;
    let config = &config.compressor;
    let compressor = &mut supply.compressor;
    let by_engine = config.supply == CompressorSupply::Engine;
    let preset = config.preset(compressor.preset);
    let max_pressure = preset.max_factor * reachable(compressor.max_pressure, compressor.faulty);
    let min_pressure = preset.min_factor * reachable(compressor.min_pressure, compressor.faulty);
    let speed = preset.speed_factor * config.speed;

    if preset.allow > 0.5 {
        compressor.allowed = preset.allow > 1.5;
    }
    if config.supply == CompressorSupply::Converter {
        compressor.allowed = inputs.converter_allowed;
    }

    compressor.power_time = if inputs.power {
        compressor.power_time + dt
    } else {
        0.0
    };
    let ready = inputs.power && compressor.power_time >= config.start_delay;
    let enabled = compressor.allowed_locally && (start(config) == Start::Automatic || compressor.allowed);

    let too_low = pressure < min_pressure;
    let too_high = pressure > max_pressure;
    let governor = max_pressure - min_pressure > 0.0001;
    compressor.governor_locked = governor && !too_low && (too_high || compressor.governor_locked);
    let locked = compressor.governor_locked || inputs.coupled_governor_lock;

    let was_running = compressor.running;
    compressor.running =
        ready && enabled && (!locked || by_engine) && (was_running || inputs.switching_delay_passed);
    let mut outcome = Outcome {
        switched: compressor.running != was_running,
        vented: false,
    };
    let second_pressure = preset.min_factor * config.second_pressure;
    compressor.second_running = config.second_pressure > 0.0
        && compressor.running
        && !locked
        && !too_high
        && (compressor.second_running || pressure < second_pressure);
    if !compressor.running {
        return outcome;
    }

    let speed = if compressor.second_running {
        2.0 * speed
    } else {
        speed
    };
    let added = speed * (2.0 * max_pressure - pressure) / max_pressure;
    supply.compressed_volume += if by_engine {
        // the faster the engine, the more air; locked by the governor the compressor lets it out again
        added * inputs.engine_rpm_ratio * dt * if compressor.governor_locked { 0.0 } else { 1.0 }
    } else {
        added * dt
    };

    if too_high && (!governor || by_engine) {
        // nothing stops the compressor at the top pressure, so the air is let out
        outcome.vented = true;
        supply.compressed_volume *= if !governor {
            VENTED_WITHOUT_GOVERNOR
        } else if config.tank_valve {
            min_pressure / max_pressure
        } else {
            VENTED_BY_ENGINE_DRIVE
        };
        if !governor || config.tank_valve {
            compressor.governor_locked = false;
        }
    }
    outcome
}

/// Switches the compressor, one started by hand only. Returns whether that changed it (`CompressorSwitch`).
pub fn compressor_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let own = turn.own();
    let air = &own.definition.fiz.air;
    if start(&air.compressor) != Start::Manual {
        return Ok(false);
    }
    let allowed = &mut own.state.air.supply.compressor.allowed;
    let before = *allowed;
    if air.main_reservoir_volume > 0.0 && air.compressor.speed > 0.0 {
        *allowed = on;
    }
    notify(
        turn,
        scope,
        WireCommand::CompressorSwitch,
        if on { 1.0 } else { 0.0 },
    );
    Ok(turn.state().air.supply.compressor.allowed != before)
}

/// Sets the programmer of the compressors to a position. Returns whether that changed it (`ChangeCompressorPreset`).
pub fn change_compressor_preset(turn: &mut Turn<'_, '_>, change: i32, scope: Scope) -> CommandResult {
    let own = turn.own();
    let positions = own.definition.fiz.air.compressor.preset_positions;
    let preset = &mut own.state.air.supply.compressor.preset;
    let before = *preset;
    *preset = change.max(0).min(positions);
    // the others get the position as it was asked for, and hold it within their own
    notify(turn, scope, WireCommand::CompressorPreset, f64::from(change));
    Ok(turn.state().air.supply.compressor.preset != before)
}
