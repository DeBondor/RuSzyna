// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/setup.cpp, physics/components/traction.cpp, physics/components/selective.cpp, physics/components/diesel.cpp
//! What follows from several sections together, once all of the file is read.

use std::f64::consts::PI;

use super::circuit::Vehicle;
use super::line::At;
use super::{
    AutoRelay, BrakeSubsystem, BrakeSystem, Circuit, CompressorSupply, Control, DieselGenerator,
    DynamicBrakeControl, EimController, EngineKind, FizDef, PowerKind, ShuntModeGenerator, SourceDetails,
    SourceKind, Start, UniversalEmergency, lights, steam,
};

/// How many rows `MotorParamTable:` has past the one of the full field.
const MOTOR_ROWS: i32 = 10;
/// The last position of the master controller in the table of a diesel and in that of the universal controller.
const LAST_POSITION: i32 = 32;

pub(super) fn finish(def: &mut FizDef, circuit: Option<Circuit>, at: &At) {
    lights::finish(def);
    steam::finish(def, at);
    controls(def, at);
    diesel_electric(def, circuit, at);
    checks(def, at);
    brakes(def, at);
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
    let by_short_table = def.engine.kind.is_diesel() || control.eim_controller == EimController::List;
    if by_short_table && control.main_positions > LAST_POSITION {
        at.warning(format!(
            "Cntrl. MCPN={} is more than the table of the positions can have; {LAST_POSITION} taken",
            control.main_positions
        ));
        control.main_positions = LAST_POSITION;
    }
    universal_emergency_brake(control, def.engine.kind, at);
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
        universal_emergency_position(control, at);
    }
}

/// What the emergency brake position of the universal controller brakes with, on the vehicle there is
/// (`CheckUniversalEmergencyBrake`).
fn universal_emergency_brake(control: &mut Control, engine: EngineKind, at: &At) {
    let emergency = &mut control.universal.emergency;
    if *emergency == UniversalEmergency::None {
        return;
    }
    if control.eim_controller != EimController::List {
        at.error("Cntrl. UniCtrlEmergency ignored: it works only with EIMCtrlType=3");
        *emergency = UniversalEmergency::None;
    } else if *emergency == UniversalEmergency::Blending && engine != EngineKind::ElectricInductionMotor {
        // the brakes of a unit are blended only when it is driven from a vehicle with induction motors: elsewhere nothing would
        // brake with the brake pipe charged. A car without an engine has the key as a part of its unit, which is no mistake
        if engine != EngineKind::None {
            at.error(
                "Cntrl. UniCtrlEmergency=Blending works only with EngineType=ElectricInductionMotor; taken as BrakePipe",
            );
        }
        *emergency = UniversalEmergency::BrakePipe;
    }
}

/// That position needs one without power above it: the vehicle would be left in the emergency brake whenever its driver takes
/// the power off (`CheckUniversalEmergency`).
fn universal_emergency_position(control: &mut Control, at: &At) {
    let needed = control.universal_emergency_positions();
    if needed == 0 {
        return;
    }
    let gives_power = |row: usize| {
        let position = control.universal.positions.get(row);
        position.is_some_and(|position| position.max > 0.0)
    };
    if control.universal.no_power_position == 0
        && control.main_positions > 1
        && !gives_power(0)
        && !gives_power(1)
    {
        // no row under the last gives power, which the search for them leaves out
        control.universal.no_power_position = control.main_positions - 1;
    }
    if control.universal.no_power_position < needed {
        at.error("Cntrl. UniCtrlEmergency ignored: UCList: has no position without power above the row 0");
        control.universal.emergency = UniversalEmergency::None;
    }
}

/// Tells what of the button of field shunting does nothing (`completeFieldShuntButton`).
fn shunt_button(control: &Control, at: &At) {
    let (first, last) = (control.shunt_button_first, control.shunt_button_last);
    if (first, last) == (0, 0) {
        return;
    }
    if first <= 0 || last < first {
        at.warning(format!(
            "Engine: ShuntButtonFirst={first} ShuntButtonLast={last}: there are no positions of the controller between them; the vehicle has no button of field shunting"
        ));
        return;
    }
    if last > control.main_positions {
        at.warning(format!(
            "Engine: ShuntButtonLast={last} is over the last position of the controller, {}",
            control.main_positions
        ));
    }
    if control.auto_relay != AutoRelay::None {
        at.warning("Engine: ShuntButtonFirst: expected AutoRelay=No with it; the relays shunt the field, the driver has no button");
    } else if control.coupled {
        at.warning("Engine: ShuntButtonFirst: with CoupledCtrl=Yes the master controller shunts the field, the driver has no button");
    } else if control.second_positions <= 0 {
        at.warning("Engine: ShuntButtonFirst: the vehicle has no stage of field shunting (SCPN), the button closes nothing");
    }
}

/// Tells what of the curves and of the motor of the generator does nothing (`completeDEMotor`).
fn generator(generator: &DieselGenerator, stages: i32, at: &At) {
    let has = |curves: &[Vec<(f64, f64)>]| curves.iter().any(|curve| !curve.is_empty());
    let has_curves = has(&generator.curves);
    if has(&generator.shunted_curves) && !has_curves {
        at.warning(
            "DEGenUIShunt: without DEGenUI: the generator has no characteristic; the table does nothing",
        );
    }
    let motor = &generator.motor;
    if !motor.is_defined() {
        if motor.flux_saturation > 0.0 || motor.froelich_slope > 0.0 || motor.resistance > 0.0 {
            at.warning(
                "DEMotor: needs a curve (FluxSat or FroelichSlope) and a Resistance; the motors are those of MotorParamTable:",
            );
        }
        return;
    }
    if !has_curves {
        at.warning("DEMotor: without DEGenUI: there is no balance of the generator; the motor does nothing");
    }
    let shares = generator.field_shares.len();
    if usize::try_from(stages).is_ok_and(|stages| shares < stages) {
        at.warning(format!(
            "DEMotor: has {shares} shares of the field (FieldShare1 on) for {stages} stages of shunting (SCPN); the others keep the last one"
        ));
    }
}

fn diesel_electric(def: &mut FizDef, circuit: Option<Circuit>, at: &At) {
    let last_position = def.control.main_positions;
    let is_one = def.engine.kind == EngineKind::DieselElectric;
    if is_one {
        shunt_button(&def.control, at);
        generator(&def.diesel_electric.generator, def.control.second_positions, at);
    }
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
        dynamic_brake: electric.dynamic_brake.control != DynamicBrakeControl::None,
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

fn brakes(def: &mut FizDef, at: &At) {
    let brakes = &mut def.brakes;
    if brakes.dynamic.split_from_pneumatic && brakes.blending.ed_fade_rate > 0.0 {
        at.warning("Blending: EdFadeRate ignored: with SplitEDPneumaticBrake the electrodynamic brake has a lever of its own");
        brakes.blending.ed_fade_rate = 0.0;
    }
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
    let motors = &mut def.induction;
    if def.engine.kind != EngineKind::ElectricInductionMotor && !motors.supply_systems.is_empty() {
        at.warning("SupplySystem1: to SupplySystem4: ignored: only a vehicle with EngineType=ElectricInductionMotor has them");
        motors.supply_systems.clear();
    }
    if power.genset.is_none() {
        // the newer original takes the threshold of the genset away with the genset
        motors.traction_cut.genset_speed = 0.0;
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
