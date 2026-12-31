// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/setup.cpp, physics/components/traction.cpp, physics/components/selective.cpp, physics/components/diesel.cpp
//! What follows from several sections together, once all of the file is read.

use std::f64::consts::PI;

use super::circuit::Vehicle;
use super::line::At;
use super::{
    BrakeSubsystem, BrakeSystem, Circuit, CompressorSupply, EimController, EngineKind, FizDef, PowerKind,
    ShuntModeGenerator, SourceDetails, SourceKind, Start, lights, steam,
};

/// How many rows `MotorParamTable:` has past the one of the full field.
const MOTOR_ROWS: i32 = 10;

pub(super) fn finish(def: &mut FizDef, circuit: Option<Circuit>, at: &At) {
    lights::finish(def);
    steam::finish(def, at);
    controls(def, at);
    diesel_electric(def, circuit, at);
    checks(def, at);
    brakes(def);
    power(def, at);
    security(def);
}

fn controls(def: &mut FizDef, at: &At) {
    if def.power.battery_voltage == 0.0 {
        def.control.starts.battery = Start::Disabled;
    }
    if def.air.compressor.supply == CompressorSupply::MainCircuit && def.engine.kind.is_diesel() {
        // older definitions of diesels say so and mean the engine
        def.air.compressor.supply = CompressorSupply::Engine;
    }
    let by_motor_rows = matches!(
        def.engine.kind,
        EngineKind::ElectricSeriesMotor | EngineKind::DieselEngine | EngineKind::DieselElectric
    );
    let control = &mut def.control;
    if by_motor_rows && control.second_positions > MOTOR_ROWS {
        at.warning(format!(
            "Cntrl. SCPN={} is more than MotorParamTable: can have; {MOTOR_ROWS} taken",
            control.second_positions
        ));
        control.second_positions = MOTOR_ROWS;
    }
    if control.eim_controller == EimController::List {
        let positions = usize::try_from(control.main_positions).unwrap_or(0);
        let first = control
            .universal
            .positions
            .iter()
            .take(positions)
            .position(|position| position.max > 0.0);
        if let Some(first) = first {
            control.universal.no_power_position =
                i32::try_from(first).unwrap_or(i32::MAX).saturating_sub(1).max(0);
        }
    }
}

fn diesel_electric(def: &mut FizDef, circuit: Option<Circuit>, at: &At) {
    let last_position = def.control.main_positions;
    let is_one = def.engine.kind == EngineKind::DieselElectric;
    let electric = &mut def.diesel_electric;
    if is_one {
        // the rows the emergency list lacks are those of the main one
        let had = electric.emergency_positions.len();
        let rows = usize::try_from(last_position.clamp(0, 32)).unwrap_or(0) + 1;
        if had > 0 && had < rows {
            at.warning(format!(
                "WWListEmergency: has {had} of {rows} rows; the others are taken from WWList:"
            ));
            for index in had..rows {
                let mut row = electric.positions.get(index).cloned().unwrap_or_default();
                row.shunt_mode = ShuntModeGenerator::default();
                electric.emergency_positions.push(row);
            }
        }
        if electric.current_relay.block > 0.0 && electric.current_relay.release <= 0.0 {
            at.warning("Engine: ShuntCurrentBlock without ShuntCurrentRelease: the relay drops out only at no current");
        }
        if let Some(relay) = &electric.resistance_relay {
            let given = relay
                .pick_up
                .iter()
                .take_while(|resistance| **resistance != 0.0)
                .count();
            let working = relay
                .pick_up
                .iter()
                .zip(&relay.drop_out)
                .take_while(|(pick_up, drop_out)| **pick_up > 0.0 && drop_out < pick_up)
                .count();
            if working < given {
                at.warning(format!(
                    "Engine: ShuntResistanceOn: stage {} doesn't drop out under what it picks up at; it and those after it have no relays",
                    working + 1
                ));
            }
        }
    }
    let governor = &electric.governor;
    let has_fill_steps = governor.enabled && governor.droop > 0.0;
    let vehicle = Vehicle {
        diesel_electric: is_one,
        governor: governor.enabled,
        powered_axles: def.wheels.powered_axles,
        positions: last_position,
        fill_steps: if has_fill_steps {
            governor.fill_steps.len()
        } else {
            0
        },
    };
    electric.circuit = circuit.and_then(|circuit| circuit.complete(&vehicle, at));
}

fn checks(def: &FizDef, at: &At) {
    if def.engine.kind == EngineKind::ElectricSeriesMotor && def.wheels.axle_arrangement.contains('o') {
        let motors = def
            .series
            .resistors
            .get(1)
            .map_or(0, |row| i64::from(row.branches) * i64::from(row.motors));
        if motors != i64::from(def.wheels.powered_axles) {
            at.warning(format!(
                "RList: the first position drives {motors} motors, the vehicle has {} powered axles by Axle={}",
                def.wheels.powered_axles, def.wheels.axle_arrangement
            ));
        }
    }
    if def.brakes.system == BrakeSystem::Individual && def.brakes.subsystem != BrakeSubsystem::None {
        at.warning("Cntrl. BrakeSystem=Individual with a distributor in BrakeValve of Brake:");
    }
}

fn brakes(def: &mut FizDef) {
    let brakes = &mut def.brakes;
    let loaded = brakes.max_cylinder_pressure.loaded;
    if brakes.valve_volume == 0.0 && loaded > 0.0 && brakes.system != BrakeSystem::Individual {
        let cylinders = &brakes.cylinders;
        brakes.valve_volume = loaded / (5.0 - loaded)
            * (cylinders.radius * cylinders.radius * cylinders.stroke * f64::from(cylinders.count) * PI)
            * 1000.0;
        if !brakes.valve_volume.is_finite() {
            // exactly 5 bar in the cylinder
            brakes.valve_volume = 0.0;
        }
    }
    if brakes.valve_volume == 0.0 {
        brakes.valve_volume = 0.01;
    }

    // by the regulations, where the file is silent; the first of the four isn't used
    for (delay, default) in brakes.delays.iter_mut().zip([15.0, 4.0, 25.0, 25.0]).skip(1) {
        if *delay == 0.0 {
            *delay = default;
        }
    }

    // a pipe of a locomotive or of a motor coach is wider: the setting G (1) without R (4), or an engine
    let delays = brakes.available_delays.flags();
    let wide = delays & 1 != 0 && (delays & 4 == 0 || def.body.power > 1.0);
    brakes.pipe_section = if wide { 0.792 } else { 0.507 };
}

fn power(def: &mut FizDef, at: &At) {
    let power = &mut def.power;
    let from_wire = power.engine.kind == SourceKind::CurrentCollector;
    if power.genset.is_some() && !(from_wire && def.engine.kind == EngineKind::ElectricInductionMotor) {
        at.warning("Power: GensetPower works only with EngineType=ElectricInductionMotor and EnginePower=CurrentCollector; left out");
        power.genset = None;
    }
    // older definitions don't tell what feeds the heating
    if from_wire && power.heating.kind == SourceKind::NotDefined {
        power.heating.kind = SourceKind::Main;
    }
    if power.heating.kind == SourceKind::NotDefined && def.heating.power > 0.0 {
        power.heating.kind = SourceKind::PowerCable;
        power.heating.details = SourceDetails::PowerCable {
            power: PowerKind::Electric,
            steam_pressure: 0.0,
        };
    }
}

fn security(def: &mut FizDef) {
    // the magnet is in the middle of the vehicle, if the file doesn't tell
    let (location, length) = (&mut def.control.security.magnet_location, def.body.length);
    if *location == 0.0 {
        *location = length / 2.0 - 0.5;
    }
    *location = location.min(length).max(0.0);
}
