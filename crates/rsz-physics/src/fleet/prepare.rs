// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (UpdateBeforeMovement, updateTractionVoltage, updateDriver, switchOffMainsWithoutBattery), vehicle/dynamic/consist.cpp (GetEPP)
//! What a vehicle gets once a frame, before the movement of its last step.

use rsz_core::End;
use rsz_vehicle_def::fiz::{Couplings, EimController, EngineKind};

use super::Turn;
use crate::commands::WireCommand;
use crate::commands::relay::send_ctrl_to_next;
use crate::event::{Event, MessageKind};
use crate::input::Catenary;
use crate::state::{Detail, VehicleState};
use crate::types::{CouplingSet, Scope, TractionMode};
use crate::vehicle::Vehicle;
use crate::{air, controllers, electrics};

/// The gap in the wire a vehicle doesn't notice \[s\]: under a section insulator it lasts 0.15 s at 25 km/h.
const BRIDGED_GAP: f64 = 0.2;
/// The most vehicles a train is searched for, should its couplings go round in a circle.
const LONGEST_TRAIN: usize = 300;

/// The part which looks at the vehicle alone. Returns whether it is moved in this frame.
pub(super) fn own(vehicle: &mut Vehicle, total: f64) -> bool {
    let state = &vehicle.state;
    if state.detail == Detail::Kinematic || !(state.body.awake || state.attended) {
        return false;
    }
    vehicle.prepared = true;
    let input = vehicle.input;
    let (definition, state) = vehicle.parts();
    state.body.weather = input.weather;
    state.body.inside_consist = End::BOTH
        .iter()
        .all(|end| !state.couplers[*end].couplings.is_none());
    let voltage = if definition.has_collectors() {
        voltage_of_wire(state, total)
    } else {
        0.95 * definition.fiz.power.engine.max_voltage
    };
    state.electrics.pantograph_circuit.supply_voltage = voltage;
    vehicle.supply = Catenary {
        voltage,
        frequency: 0.0,
        max_current: 7500.0,
        resistance: 0.3,
    };
    let state = &mut vehicle.state;
    state.security.person_driving = state.driver.is_some_and(|driver| driver.person);
    true
}

/// The voltage from the wire, kept over a short gap of it (`updateTractionVoltage`).
fn voltage_of_wire(state: &mut VehicleState, total: f64) -> f64 {
    let circuit = &mut state.electrics.pantograph_circuit;
    let voltage = circuit.voltage[End::Rear]
        .abs()
        .max(circuit.voltage[End::Front].abs());
    if voltage > 0.0 {
        circuit.no_voltage_time = 0.0;
        return voltage;
    }
    circuit.no_voltage_time += total;
    if circuit.no_voltage_time <= BRIDGED_GAP {
        circuit.supply_voltage
    } else {
        voltage
    }
}

/// Whether the rest needs the train of the vehicle: it is driven, or its wire has just been dead for too long.
pub(super) fn needs_train(vehicle: &Vehicle, total: f64) -> bool {
    vehicle.state.driver.is_some_and(|driver| driver.primary) || loses_power(&vehicle.state, total)
}

/// Whether the wire has been dead for longer than a gap since this frame.
fn loses_power(state: &VehicleState, total: f64) -> bool {
    let time = state.electrics.pantograph_circuit.no_voltage_time;
    time > BRIDGED_GAP && time - total <= BRIDGED_GAP
}

/// The part which needs the train.
pub(super) fn train(turn: &mut Turn<'_, '_>, total: f64) {
    tell_lost_power(turn, total);
    let state = turn.state();
    let wrecked = state.body.damage.has(crate::types::Damage::DERAILED)
        && state.derailment.reason == rsz_dynamics::derailment::Reason::RoadCollision;
    // a wreck of a road collision isn't driven any more
    if wrecked || !state.driver.is_some_and(|driver| driver.primary) {
        return;
    }
    let pressure = average_pipe_pressure(turn);
    turn.state_mut().air.brakes.equivalent_pipe_pressure = pressure;

    let engine = turn.definition().engine();
    let control = &turn.definition().fiz.control;
    let speed_control = control.speed_control.present;
    let diesel = matches!(engine, EngineKind::DieselEngine | EngineKind::DieselElectric);
    if diesel && control.eim_controller != EimController::Direct {
        controllers::check_eimic(turn, total);
        if speed_control {
            controllers::check_speed_ctrl(turn, total);
        }
        let state = turn.state_mut();
        let integrated = &mut state.controllers.integrated;
        integrated.effective = integrated.demand.min(state.controllers.speed_control.limit);
        let effective = integrated.effective;
        let direction = f64::from(state.cab.active);
        send_ctrl_to_next(
            turn,
            WireCommand::IntegratedController,
            effective,
            direction,
            Couplings::CONTROL,
        );
    }
    if engine == EngineKind::ElectricInductionMotor {
        air::distribute_induction_braking(turn, total);
    }
}

/// The driver is told once when a raised pantograph finds no voltage. The original writes it down in every frame.
fn tell_lost_power(turn: &mut Turn<'_, '_>, total: f64) {
    let state = turn.state();
    let electrics = &state.electrics;
    let time = electrics.pantograph_circuit.no_voltage_time;
    let raised = End::BOTH.iter().any(|end| electrics.pantographs[*end].active);
    if !loses_power(state, total)
        || !raised
        || state.body.speed <= 0.5
        || !state.traction.main.line_breaker.closed
        || electrics.traction_mode == TractionMode::Genset
    {
        return;
    }
    if electrics::trainset_high_voltage(turn) < 0.1 {
        turn.message(MessageKind::Fault, "physics.electrics.lost_power", &[time], None);
    }
}

/// The pressure in the brake pipe over the train, by the lengths of the vehicles joined by their hoses \[bar\] (`GetEPP`). In
/// single precision, as in the original.
fn average_pipe_pressure(turn: &Turn<'_, '_>) -> f64 {
    let mut pressure = 0.0;
    let mut length = 0.0;
    for first in End::BOTH {
        let mut end = first;
        let mut vehicle = Some(turn.vehicle());
        for _ in 0..LONGEST_TRAIN {
            let Some(here) = vehicle else { break };
            let long = here.definition().length();
            pressure += here.state.air.brake_pipe.pressure * long;
            length += long;
            let coupler = &here.state.couplers[end];
            let Some(next) = coupler
                .coupled
                .filter(|_| coupler.couplings.has(Couplings::BRAKE_HOSE))
            else {
                break;
            };
            end = next.end.other();
            vehicle = turn.other(next.vehicle);
        }
    }
    // the vehicle itself was counted from both of its ends
    let long = turn.definition().length();
    pressure -= turn.state().air.brake_pipe.pressure * long;
    length -= long;
    if length > 0.0 {
        f64::from((pressure / length) as f32)
    } else {
        turn.state().air.brake_pipe.pressure
    }
}

/// The line breaker opens with the low voltage circuits dead, but for diesel engines with a gearbox and for hand cars
/// (`switchOffMainsWithoutBattery`). A whole electric multiple unit is switched off, of others only the vehicle.
pub(super) fn switch_off_mains_without_battery(turn: &mut Turn<'_, '_>) {
    let low_voltage = &turn.state().electrics.low_voltage;
    let supplied = low_voltage.power_24v || low_voltage.power_110v;
    let engine = turn.definition().engine();
    if !turn.state().traction.main.line_breaker.closed
        || supplied
        || matches!(engine, EngineKind::DieselEngine | EngineKind::WheelsDriven)
        // that of a steam locomotive stands for a valve, which its boiler holds open
        || turn.definition().steam.is_some()
    {
        return;
    }
    let unit = turn.definition().train_kind() == rsz_vehicle_def::fiz::TrainKind::Emu;
    let scope = if unit { Scope::Unit } else { Scope::Local };
    if electrics::main_switch(turn, false, scope) == Ok(true) {
        turn.emit(Event::OutOfTheOrdinary);
    }
}
