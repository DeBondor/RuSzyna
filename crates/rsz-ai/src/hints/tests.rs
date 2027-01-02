// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_driver_hints_characterisation.cpp, tests/unit/test_ai_hints.cpp
//! What each step takes back and in which states of a train it is done, by the table the original keeps of it. What the computer
//! does for a step is tested where its commands are.

use std::collections::BTreeMap;

use rsz_brakes::{BrakeStatus, HandlePosition};
use rsz_core::{End, VehicleId};
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::VehicleState;
use rsz_physics::couplers::state::Adapter;
use rsz_physics::types::{HAND_BRAKE_NOTCHES, Horns, LampSet, Side};
use rsz_vehicle::lights::{HEAD_OF_TRAIN, RED_LAMPS};
use rsz_vehicle_def::fiz::{
    AntiSlipBrake, BrakeSystem, CouplerKind, DoorControl, EimController, EngineKind, FizDef, HandleKind,
    LineContactorsInterlock, LocalBrakeKind, ResistorPosition, SourceKind, Start,
};

use super::cues::WRONG_TRACK;
use super::{Hint, Hints};
use crate::driver::Driver;
use crate::orders::Orders;
use crate::state::NO_ACCELERATION;
use crate::testing::{Yard, track};

const TABLE: &str = include_str!("data/driver_hints.txt");
const LAST_NOTCH: i32 = 43;
const LAST_FIELD: i32 = 6;

/// The step of a key, as the table has it.
fn hint(key: &str) -> Hint {
    let known = |hint: &&Hint| hint.text_key().strip_prefix("ai.hint.") == Some(key);
    *Hint::ALL.iter().find(known).expect("a known step")
}

fn lines(first: &str) -> impl Iterator<Item = &str> {
    TABLE
        .lines()
        .filter_map(move |line| line.strip_prefix(first)?.strip_prefix(' '))
}

/// The states of the table, by their numbers.
fn states() -> Vec<&'static str> {
    lines("state")
        .map(|line| line.split_once(": ").expect("a name").1)
        .collect()
}

/// What a state has another definition of the vehicles for.
fn change_definition(state: &str, fiz: &mut FizDef) -> bool {
    let (starts, doors) = (&mut fiz.control.starts, &mut fiz.doors);
    let auto = Start::Automatic;
    match state {
        "occupied.battery automatic" => starts.battery = auto,
        "occupied.oil pump automatic" => starts.oil_pump = auto,
        "occupied.fuel pump automatic" => starts.fuel_pump = auto,
        "occupied.converter relay automatic" => starts.converter_overload_relay = auto,
        "occupied.ground relay automatic" => starts.ground_relay = auto,
        "controlled.water pump automatic" => starts.water_pump = auto,
        "dusk, lights automatic" => starts.compartment_lights = auto,
        "line contactors interlocked" => {
            starts.line_contactors_interlock = LineContactorsInterlock::Converter
        }
        "occupied.no manual brake" => fiz.brakes.local = LocalBrakeKind::Pneumatic,
        "occupied.no hand brake" => fiz.brakes.hand_brake = false,
        "occupied.no pipe lock" => fiz.brakes.pipe_lock.unlock_position = -3.0,
        "controlled.no anti-slip brake" => fiz.brakes.anti_slip = AntiSlipBrake::None,
        "controlled.notch 0, motors" => fiz.series.resistors[0].motors = 1,
        "controlled.notch 1, series" => fiz.series.resistors[1].branches = 1,
        "joint controller 0.9" | "joint controller 1" => fiz.control.eim_controller = EimController::Pace,
        "controlled.one water circuit" => fiz.diesel.heat.auxiliary_circuit = false,
        "controlled.no main reservoir" => fiz.air.main_reservoir_volume = 0.0,
        "occupied.no door lock" => doors.has_lock = false,
        "occupied.no departure signal" => doors.has_warning = false,
        "occupied.departure signal automatic" => doors.has_auto_warning = true,
        "occupied.conductor opens" => doors.open_control = DoorControl::Conductor,
        "front coupler automatic" => fiz.couplers[End::Front].kind = CouplerKind::Automatic,
        "front coupler screw" => fiz.couplers[End::Front].kind = CouplerKind::Screw,
        "rear coupler screw" => fiz.couplers[End::Rear].kind = CouplerKind::Screw,
        _ => return false,
    }
    true
}

/// The vehicles: everything by hand, every device there.
fn definition(fiz: &mut FizDef, on: bool, state: &str) {
    fiz.engine.kind = EngineKind::ElectricSeriesMotor;
    fiz.power.engine.kind = SourceKind::CurrentCollector;
    fiz.control.automatic_cab_activation = false;
    (fiz.control.main_positions, fiz.control.second_positions) = (LAST_NOTCH, LAST_FIELD);
    let row = ResistorPosition {
        branches: 2,
        ..ResistorPosition::default()
    };
    fiz.series.resistors = vec![row; LAST_NOTCH as usize + 1];
    fiz.series.resistors[0].branches = 1;
    fiz.series.resistors[4].motors = 2;
    fiz.diesel.heat.auxiliary_circuit = true;
    fiz.air.main_reservoir_volume = 1000.0;
    fiz.brakes.handle = HandleKind::FV4a;
    fiz.brakes.local = LocalBrakeKind::Manual;
    fiz.brakes.hand_brake = true;
    fiz.brakes.anti_slip = AntiSlipBrake::Manual;
    fiz.brakes.pipe_lock.unlock_position = -1.0;
    fiz.doors.open_control = DoorControl::Passenger;
    (
        fiz.doors.has_lock,
        fiz.doors.has_warning,
        fiz.doors.has_auto_warning,
    ) = (true, true, false);
    for end in End::BOTH {
        fiz.couplers[end].kind = if on {
            CouplerKind::Automatic
        } else {
            CouplerKind::Screw
        };
    }
    change_definition(state, fiz);
}

/// Sets whether a device, of whatever kind, is asked to work, asked to stop, and works.
macro_rules! device {
    ($device:expr, $enabled:expr, $disabled:expr, $active:expr) => {
        ($device.enabled, $device.disabled, $device.active) = ($enabled, $disabled, $active)
    };
}

/// The settings all states begin with, of one vehicle.
fn base_vehicle(state: &mut VehicleState, on: bool) {
    let diesel = &mut state.diesel;
    device!(diesel.oil_pump, on, !on, on);
    device!(diesel.fuel_pump, on, !on, on);
    device!(diesel.water_pump, on, !on, on);
    diesel.water_pump_breaker = on;
    (diesel.water_heater.enabled, diesel.water_heater.breaker) = (on, on);
    diesel.water_circuits_link = on;
    let electrics = &mut state.electrics;
    device!(electrics.lights.compartments, on, !on, on);
    (electrics.low_voltage.power_24v, electrics.low_voltage.power_110v) = (on, on);
    electrics.converter.overloaded = !on;
    electrics.heating.allowed = on;
    let air = &mut electrics.pantograph_air;
    (air.connected_to_main, air.compressor_running, air.valve.active) = (on, on, on);
    (air.pressure, air.pressure_lock) = (if on { 5.0 } else { 2.0 }, false);
    for end in End::BOTH {
        electrics.pantographs[end].valve.active = on;
        device!(state.traction.blowers[end], on, !on, on);
        state.couplers[end].adapter = None;
    }
    let traction = &mut state.traction;
    traction.fuse_blown = !on;
    traction.main.relays.ground_holds = on;
    traction.main.line_breaker.closed = on;
    traction.force = if on { 20.0 } else { 60_000.0 };
    let cab = &mut state.cab;
    (cab.radio, cab.radio_fuse, cab.departure_signal) = (on, on, on);
    (cab.occupied, cab.active, cab.master) = (1, i32::from(on), on);
    cab.horns = Horns(u8::from(on));
    let controllers = &mut state.controllers;
    (controllers.main, controllers.second) = if on { (0, 0) } else { (3, 1) };
    (
        controllers.direction,
        controllers.direction_absolute,
        controllers.shunt_mode,
    ) = (1, 1, false);
    controllers.integrated.effective = 0.0;
    let brakes = &mut state.air.brakes;
    brakes.spring.activate = on;
    brakes.handle.base_mut().timed = false;
    brakes.distributor.base_mut().set_releaser(on);
    brakes.levers.hand_brake = if on { HAND_BRAKE_NOTCHES } else { 0 };
    brakes.levers.independent = if on { 0.0 } else { 0.5 };
    brakes.levers.handle_smooth = if on {
        brakes.handle.position(HandlePosition::Running)
    } else {
        2.5
    };
    state.air.main_pipe.pressure = if on { 5.0 } else { 3.0 };
    state.individual.pipe_high_pressure = 50.0;
    (state.body.speed, state.body.velocity) = (0.0, 0.0);
    (state.body.sand.amount, state.body.sand.dosing) = (100.0, on);
    state.body.wheels.slipping = true;
    state.body.forces.braking = if on { 0.0 } else { 400.0 };
    (state.doors.lock_enabled, state.doors.step_enabled) = (on, on);
    security(state, if on { [0.0; 5] } else { [999.0, 1.0, 0.0, 0.0, 1.0] });
}

/// The vigilance device and the cab signal: the time of the vigilance and of the alert, whether the signal is lit.
fn security(state: &mut VehicleState, [vigilance, alert, press, velocity, lit]: [f64; 5]) {
    let rest = [0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
    let values: Vec<f64> = [vigilance, alert, press, velocity, lit]
        .into_iter()
        .chain(rest)
        .collect();
    assert!(state.security.protection.security.restore(&values));
}

/// And of the driver.
fn base_driver(driver: &mut Driver, on: bool) {
    driver.person = true;
    driver.hints = Hints::default();
    driver.service.radio_channel = if on { 5 } else { 1 };
    let train = &mut driver.train;
    (train.converter.on, train.converter.on_by_hand) = (on, on);
    (train.compressor.on, train.compressor.on_by_hand) = (on, on);
    train.line_breaker_open = !on;
    (train.acceleration, train.shade, train.ready) = (0.0, 1.0, true);
    train.brake_pressure = if on { 0.1 } else { 1.0 };
    (train.charged, train.braked) = (on, on);
    for side in Side::BOTH {
        (train.doors_open[side], train.doors_permitted[side]) = (on, on);
    }
    driver.speeds.acceleration = 1.0;
    driver.assignment.list.clear();
    driver.assignment.list.set_current(Orders::DISCONNECT);
    driver.power.too_cold = !on;
    driver.service.exchange_time = if on { 0.0 } else { 5.0 };
    driver.service.at_stop = !on;
    driver.braking.handle = if on { -1.0 } else { 2.0 };
    (driver.braking.system, driver.braking.force_air) = (BrakeSystem::Individual, false);
    driver.assignment.direction = 1;
    driver.assignment.wanted_direction = if on { 1 } else { -1 };
    driver.timers.warning = 0.0;
}

/// The states of the driver. Returns whether it is one.
fn change_driver(state: &str, driver: &mut Driver) -> bool {
    let (train, service) = (&mut driver.train, &mut driver.service);
    match state {
        "channel 5" => service.radio_channel = 5,
        "channel 7" => service.radio_channel = 7,
        "a line breaker open" => train.line_breaker_open = true,
        "no line breaker open" => train.line_breaker_open = false,
        "a converter on" => train.converter.on = true,
        "no converter on" => train.converter.on = false,
        "a converter switched on" => train.converter.on_by_hand = true,
        "no converter switched on" => train.converter.on_by_hand = false,
        "a compressor on" => train.compressor.on = true,
        "no compressor on" => train.compressor.on = false,
        "a compressor switched on" => train.compressor.on_by_hand = true,
        "no compressor switched on" => train.compressor.on_by_hand = false,
        "no acceleration" => driver.speeds.acceleration = NO_ACCELERATION,
        "not ready" | "not ready, shunt mode" => train.ready = false,
        "accelerating enough" => train.acceleration = 0.96,
        "train run" => driver.assignment.list.set_current(Orders::OBEY_TRAIN),
        "engine cold" => driver.power.too_cold = true,
        "engine warm" => driver.power.too_cold = false,
        "brakes charged" => train.charged = true,
        "brakes not charged" => train.charged = false,
        "load exchanged" => service.exchange_time = 0.0,
        "load exchange going on" => service.exchange_time = 0.5,
        "at a stop" => service.at_stop = true,
        "not at a stop" => service.at_stop = false,
        "handle -1" => driver.braking.handle = -1.0,
        "handle 0" => driver.braking.handle = 0.0,
        "braked" => train.braked = true,
        "not braked" => train.braked = false,
        "released, not ready" => (train.brake_pressure, train.ready) = (0.1, false),
        "released, ready, running" => train.brake_pressure = 0.1,
        "braked 0.4" => train.brake_pressure = 0.4,
        "ep brake" => driver.braking.system = BrakeSystem::ElectroPneumatic,
        "ep brake, pn forced" => {
            (driver.braking.system, driver.braking.force_air) = (BrakeSystem::ElectroPneumatic, true);
        }
        "direction as ordered" => driver.assignment.wanted_direction = driver.assignment.direction,
        "direction not as ordered" => driver.assignment.wanted_direction = -driver.assignment.direction,
        "horn long over" => driver.timers.warning = -4.96,
        "right doors open" => train.doors_open[Side::Right] = true,
        "right doors closed" => train.doors_open[Side::Right] = false,
        "left doors open" => train.doors_open[Side::Left] = true,
        "left doors closed" => train.doors_open[Side::Left] = false,
        "right doors permitted" => train.doors_permitted[Side::Right] = true,
        "right doors not permitted" => train.doors_permitted[Side::Right] = false,
        "left doors permitted" => train.doors_permitted[Side::Left] = true,
        "left doors not permitted" => train.doors_permitted[Side::Left] = false,
        "daylight in the shade" => train.shade = 0.5,
        _ => return false,
    }
    true
}

/// The states of the vehicle he sits in, whose engine he controls. Returns whether it is one.
fn change_vehicle(state: &str, own: &mut VehicleState) -> bool {
    let (cab, controllers) = (&mut own.cab, &mut own.controllers);
    let (electrics, diesel, traction) = (&mut own.electrics, &mut own.diesel, &mut own.traction);
    let (brakes, body) = (&mut own.air.brakes, &mut own.body);
    let at = |position| brakes.handle.position(position);
    let (running, emergency) = (at(HandlePosition::Running), at(HandlePosition::Emergency));
    let levers = &mut brakes.levers;
    let roof = &mut electrics.pantograph_air;
    let lights = &mut electrics.lights.compartments;
    match state {
        "occupied.24v on" => electrics.low_voltage.power_24v = true,
        "occupied.24v off" => electrics.low_voltage.power_24v = false,
        "occupied.cab automatic" => cab.automatic_activation = true,
        "occupied.master, cab 0" => (cab.master, cab.active) = (true, 0),
        "occupied.master, cab 1" => (cab.master, cab.active) = (true, 1),
        "occupied.no master, cab 0" => (cab.master, cab.active) = (false, 0),
        "occupied.no master, cab 1" => (cab.master, cab.active) = (false, 1),
        "occupied.radio on" => cab.radio = true,
        "occupied.radio off" => cab.radio = false,
        "occupied.radio fuse on" => cab.radio_fuse = true,
        "occupied.radio fuse off" => cab.radio_fuse = false,
        "occupied.oil pump enabled" | "occupied.oil pump active" | "occupied.oil pump off" => {
            traction.main.line_breaker.closed = false;
            let (enabled, active) = (state.ends_with("enabled"), state.ends_with("active"));
            device!(diesel.oil_pump, enabled, !enabled && !active, active);
        }
        "occupied.mains on" | "controlled.mains on" => traction.main.line_breaker.closed = true,
        "occupied.mains off" | "controlled.mains off" => traction.main.line_breaker.closed = false,
        "occupied.fuel pump enabled" => device!(diesel.fuel_pump, true, false, false),
        "occupied.fuel pump active" => device!(diesel.fuel_pump, false, false, true),
        "occupied.fuel pump off" => device!(diesel.fuel_pump, false, true, false),
        "pantographs.air from the main reservoir" => roof.connected_to_main = true,
        "pantographs.own air" => roof.connected_to_main = false,
        "pantographs.compressor on" => roof.compressor_running = true,
        "pantographs.compressor off" => roof.compressor_running = false,
        "pantographs.valve on" => roof.valve.active = true,
        "pantographs.valve off" => roof.valve.active = false,
        "pantographs.front valve on" => electrics.pantographs[End::Front].valve.active = true,
        "pantographs.front valve off" => electrics.pantographs[End::Front].valve.active = false,
        "pantographs.rear valve on" => electrics.pantographs[End::Rear].valve.active = true,
        "pantographs.rear valve off" => electrics.pantographs[End::Rear].valve.active = false,
        "occupied.4 km/h" => body.speed = 4.0,
        "occupied.60 km/h" => body.speed = 60.0,
        "pantographs.air 2.5" => roof.pressure = 2.5,
        "pantographs.air 2.7" => roof.pressure = 2.7,
        "pantographs.air 4.3" => roof.pressure = 4.3,
        "pantographs.air 4.3, locked" => (roof.pressure, roof.pressure_lock) = (4.3, true),
        "pantographs.air 4.7, locked" => (roof.pressure, roof.pressure_lock) = (4.7, true),
        "occupied.converter overloaded" => electrics.converter.overloaded = true,
        "occupied.converter not overloaded" => electrics.converter.overloaded = false,
        "occupied.ground relay holds" => traction.main.relays.ground_holds = true,
        "occupied.ground relay dropped" => traction.main.relays.ground_holds = false,
        "occupied.fuse blown" => traction.fuse_blown = true,
        "occupied.fuse whole" => traction.fuse_blown = false,
        "occupied.front blowers on" => device!(traction.blowers[End::Front], true, false, false),
        "occupied.front blowers on and off" => device!(traction.blowers[End::Front], true, true, false),
        "occupied.front blowers neither" => device!(traction.blowers[End::Front], false, false, false),
        "occupied.rear blowers on" => device!(traction.blowers[End::Rear], true, false, false),
        "occupied.rear blowers on and off" => device!(traction.blowers[End::Rear], true, true, false),
        "occupied.rear blowers neither" => device!(traction.blowers[End::Rear], false, false, false),
        "occupied.spring brake on" => brakes.spring.activate = true,
        "occupied.spring brake off" => brakes.spring.activate = false,
        "occupied.hand brake 0" => levers.hand_brake = 0,
        "occupied.hand brake 7" => levers.hand_brake = 7,
        "occupied.hand brake 20" => levers.hand_brake = HAND_BRAKE_NOTCHES,
        "controlled.notch 0, motors" => controllers.main = 0,
        "controlled.notch 1, series" | "controlled.notch 1, parallel" => controllers.main = 1,
        "controlled.top notch, field 0" => (controllers.main, controllers.second) = (LAST_NOTCH, 0),
        "controlled.top notch, top field" => {
            (controllers.main, controllers.second) = (LAST_NOTCH, LAST_FIELD)
        }
        "controlled.notch 0, field 1" => (controllers.main, controllers.second) = (0, 1),
        "controlled.notch 0, field 0" => (controllers.main, controllers.second) = (0, 0),
        "controlled.force 0" => traction.force = 0.0,
        "controlled.force -40" => traction.force = -40.0,
        "not ready, shunt mode" => controllers.shunt_mode = true,
        "joint controller 0.9" => controllers.integrated.effective = 0.9,
        "joint controller 1" => controllers.integrated.effective = 1.0,
        "controlled.water pump enabled" => device!(diesel.water_pump, true, false, false),
        "controlled.water pump enabled and disabled" => device!(diesel.water_pump, true, true, false),
        "controlled.water pump active" => device!(diesel.water_pump, false, true, true),
        "controlled.water pump off" => device!(diesel.water_pump, false, false, false),
        "controlled.water pump breaker on" => diesel.water_pump_breaker = true,
        "controlled.water pump breaker off" => diesel.water_pump_breaker = false,
        "controlled.water heater on" => diesel.water_heater.enabled = true,
        "controlled.water heater off" => diesel.water_heater.enabled = false,
        "controlled.water heater breaker on" => diesel.water_heater.breaker = true,
        "controlled.water heater breaker off" => diesel.water_heater.breaker = false,
        "controlled.water circuits linked" => diesel.water_circuits_link = true,
        "controlled.water circuits apart" => diesel.water_circuits_link = false,
        "controlled.main pipe 4.4" => own.air.main_pipe.pressure = 4.4,
        "controlled.main pipe 4.6" => own.air.main_pipe.pressure = 4.6,
        "occupied.handle running" => levers.handle_smooth = running + 0.1,
        "occupied.handle almost running" => levers.handle_smooth = running + 0.3,
        "occupied.handle emergency" => levers.handle_smooth = emergency,
        "released, ready, running" => levers.handle_smooth = running,
        "occupied.time chamber full" => {
            levers.handle_smooth = 2.5;
            brakes.handle.base_mut().timed = true;
            own.individual.pipe_high_pressure = -1.0;
        }
        "occupied.time chamber not full" => {
            levers.handle_smooth = 2.5;
            brakes.handle.base_mut().timed = true;
        }
        "occupied.full, no time chamber" => {
            levers.handle_smooth = 2.5;
            own.individual.pipe_high_pressure = -1.0;
        }
        "controlled.braking force 0" => body.forces.braking = 0.0,
        "controlled.braking force -9" => body.forces.braking = -9.0,
        "occupied.independent brake 0" => levers.independent = 0.0,
        "occupied.independent brake 0.05" => levers.independent = 0.05,
        "occupied.independent brake 0.9" => levers.independent = 0.9,
        "occupied.independent brake 1" => levers.independent = 1.0,
        "occupied.reverser forward, cab 1" => (controllers.direction, cab.active) = (1, 1),
        "occupied.reverser backward, cab 1" => (controllers.direction, cab.active) = (-1, 1),
        "occupied.reverser backward, cab -1" => (controllers.direction, cab.active) = (-1, -1),
        "occupied.reverser neutral" => controllers.direction = 0,
        "controlled.no sand" => body.sand.amount = 0.0,
        "controlled.sanding" => body.sand.dosing = true,
        "controlled.not sanding" => body.sand.dosing = false,
        "controlled.not slipping" => body.wheels.slipping = false,
        "controlled.anti-slip brake on" => {
            brakes.distributor.base_mut().status = BrakeStatus::ANTI_SLIP_HOLD;
        }
        "occupied.horn on" => cab.horns = Horns(2),
        "occupied.horn off" => cab.horns = Horns::NONE,
        "occupied.doors locked" => own.doors.lock_enabled = true,
        "occupied.doors not locked" => own.doors.lock_enabled = false,
        "occupied.departure signal on" => cab.departure_signal = true,
        "occupied.departure signal off" => cab.departure_signal = false,
        "occupied.doorsteps on" => own.doors.step_enabled = true,
        "occupied.doorsteps off" => own.doors.step_enabled = false,
        "dusk, lights enabled" => device!(lights, true, false, false),
        "dusk, lights enabled and disabled" => device!(lights, true, true, false),
        "dusk, lights active" => device!(lights, false, true, true),
        "dusk, lights off" => device!(lights, false, false, false),
        "occupied.heating on" => electrics.heating.allowed = true,
        "occupied.heating off" => electrics.heating.allowed = false,
        "occupied.vigilance alone" => security(own, [999.0, 1.0, 0.0, 0.0, 0.0]),
        "occupied.cab signal alone" => security(own, [0.0, 1.0, 0.0, 0.0, 1.0]),
        "occupied.both, no alert yet" => security(own, [999.0, 0.0, 0.0, 0.0, 1.0]),
        "front adapter" | "rear adapter" => {
            let end = if state == "front adapter" {
                End::Front
            } else {
                End::Rear
            };
            own.couplers[end].adapter = Some(Adapter {
                kind: CouplerType::Automatic,
                length: 0.3,
                height: 1.0,
            });
        }
        "tb1, rear cab" => cab.active = -1,
        "tb1, backward" | "dark, backward" => controllers.direction = -1,
        "occupied.releaser on" => brakes.distributor.base_mut().set_releaser(true),
        "occupied.releaser off" => brakes.distributor.base_mut().set_releaser(false),
        _ => return false,
    }
    true
}

/// The lamps of the first and the last vehicle, front and rear. Those the original's table takes as not lit show the upper one
/// alone here, which no signal has.
fn lamps(state: &str) -> Option<[[LampSet; 2]; 2]> {
    let (left, right) = (LampSet::HEADLIGHT_LEFT, LampSet::HEADLIGHT_RIGHT);
    let (none, dark) = (LampSet::HEADLIGHT_UPPER, LampSet::NONE);
    Some(match state {
        "nothing" => [[none, none], [none, none]],
        "pc1 alone" => [[HEAD_OF_TRAIN, none], [none, none]],
        "pc2 alone" => [[WRONG_TRACK, none], [none, none]],
        "pc5 alone" => [[none, none], [none, RED_LAMPS]],
        "tb1" => [[right, none], [none, left]],
        "tb1 at the front alone" => [[right, none], [none, none]],
        "tb1, rear cab" => [[none, right], [left, none]],
        "tb1, backward" => [[none, left], [right, none]],
        "dark" => [[dark, none], [none, dark]],
        "dark at the end alone" => [[none, none], [none, dark]],
        "dark, backward" => [[none, dark], [dark, none]],
        _ => return None,
    })
}

/// A train of the table in one of its states.
fn train_in(state: &str, on: bool) -> (Yard, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 500.0, ""));
    let first = yard.put("v0", "line", 200.0, |fiz| definition(fiz, on, state));
    let last = yard.put("v1", "line", 186.0, |fiz| definition(fiz, on, state));
    yard.couple(&[first, last]);
    yard.man(first, true);
    yard.brightness = if on { 1.0 } else { 0.1 };
    let mut known = {
        let mut fiz = FizDef::default();
        definition(&mut fiz, on, "nothing");
        change_definition(state, &mut fiz)
    };
    match state {
        "daylight" | "daylight in the shade" => (yard.brightness, known) = (0.41, true),
        "night" => (yard.brightness, known) = (0.3, true),
        _ if state.starts_with("dusk") => (yard.brightness, known) = (0.37, true),
        "trainman" | "trainman, train in control" => known = true,
        // whoever starts the blowers by himself has both of them
        "occupied.front blowers automatic" | "occupied.rear blowers automatic" => known = true,
        _ => {}
    }
    yard.settings.trainman = state.starts_with("trainman");
    let lit = lamps(state);
    for (id, place) in [(first, 0), (last, 1)] {
        let own = &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state;
        base_vehicle(own, on);
        if let Some(lit) = lit {
            let lights = &mut own.electrics.lights.lit;
            [lights[End::Front], lights[End::Rear]] = lit[place];
        }
        if place == 0 {
            known |= change_vehicle(state, own);
        }
    }
    let driver = yard.drivers.get_mut(first).expect("there");
    base_driver(driver, on);
    known |= change_driver(state, driver);
    assert!(known || lit.is_some(), "the state {state} is not known");
    (yard, first)
}

#[test]
fn a_step_takes_back_what_the_original_does() {
    let (mut yard, id) = train_in("nothing", false);
    let mut seen = 0;
    for line in lines("back") {
        let (step, back) = line.split_once(':').expect("a list");
        let (key, parameter) = step.split_once(' ').expect("a number");
        let own = hint(key);
        let mut expected: Vec<Hint> = back.split_whitespace().map(hint).collect();
        expected.sort();
        let left = yard.with(id, |driver, scene| {
            driver.hints = Hints::default();
            for other in Hint::ALL.iter().filter(|other| **other != own) {
                driver.hints.add(*other, 0.0);
            }
            driver.cue(scene, own, parameter.parse().expect("a number"));
            std::mem::take(&mut driver.hints)
        });
        let mut gone: Vec<Hint> = Hint::ALL
            .iter()
            .copied()
            .filter(|other| *other != own && !left.has(*other))
            .collect();
        gone.sort();
        assert_eq!(gone, expected, "{key}");
        seen += 1;
    }
    assert_eq!(seen, 115);
}

/// Whether the table can be compared here: the lamps of the original's bench show all signals at once or none, and its assistant
/// and its blowers are stood in for.
fn compares(hint: Hint, parameter: f32, state: &str, on: bool) -> bool {
    match hint {
        // the original looks at the front coupler for both ends
        Hint::AdapterAttach | Hint::AdapterRemove => parameter == 0.0,
        // the assistant lights them here for good
        Hint::TailLampsPc5 if state.starts_with("trainman") => false,
        Hint::HeadLampsPc1
        | Hint::HeadLampsPc2
        | Hint::TailLampsPc5
        | Hint::ShuntLampsTb1
        | Hint::LampsOff => !on && lamps(state).is_some(),
        Hint::FrontBlowersOn | Hint::RearBlowersOn => !state.ends_with("blowers automatic"),
        _ => true,
    }
}

#[test]
fn a_step_is_done_in_the_states_of_the_original() {
    let states = states();
    assert_eq!(states.len(), 207);
    let mut faults = Vec::new();
    let mut compared = 0;
    for on in [false, true] {
        let table: Vec<(Hint, f32, BTreeMap<usize, bool>)> = lines(if on { "on" } else { "off" })
            .map(|line| {
                let (step, done) = line.split_once(": ").expect("a list");
                let (key, parameter) = step.split_once(' ').expect("a number");
                let mut done = done.split(' ');
                let first = done.next() == Some("1");
                let others: Vec<usize> = done.map(|state| state.parse().expect("a number")).collect();
                let all = (0..states.len()).map(|state| (state, others.contains(&state) != first));
                (hint(key), parameter.parse().expect("a number"), all.collect())
            })
            .collect();
        assert_eq!(table.len(), 115);
        for (number, state) in states.iter().enumerate() {
            let (mut yard, id) = train_in(state, on);
            for (hint, parameter, done) in &table {
                if !compares(*hint, *parameter, state, on) {
                    continue;
                }
                let is_done = yard.with(id, |driver, scene| {
                    driver.hints = Hints::default();
                    driver.cue(scene, *hint, *parameter);
                    !driver.hints.has(*hint)
                });
                compared += 1;
                if is_done != done[&number] {
                    faults.push(format!(
                        "{hint:?}({parameter}) in {state}, on {on}: done {is_done}"
                    ));
                }
            }
        }
    }
    assert!(
        faults.is_empty(),
        "{} of {compared}:\n{}",
        faults.len(),
        faults.join("\n")
    );
    assert!(compared > 44_000, "{compared}");
}

#[test]
fn an_adapter_is_wanted_at_the_end_it_is_asked_for() {
    for (parameter, own, other) in [
        (0.0, "front adapter", "rear adapter"),
        (1.0, "rear adapter", "front adapter"),
    ] {
        for (state, attached) in [(own, true), (other, false)] {
            let (mut yard, id) = train_in(state, false);
            let waits = yard.with(id, |driver, scene| {
                driver.cue(scene, Hint::AdapterAttach, parameter);
                driver.cue(scene, Hint::AdapterRemove, parameter);
                [Hint::AdapterAttach, Hint::AdapterRemove].map(|hint| driver.hints.has(hint))
            });
            assert_eq!(waits, [!attached, attached], "{parameter} {state}");
        }
    }
}

#[test]
fn the_force_of_the_electropneumatic_brake_is_held_by_a_handle_with_a_position_for_it() {
    // a driver of a unit with such a handle, or one without
    let unit = |kind: HandleKind| {
        let mut yard = Yard::new(&track("line", 0.0, 500.0, ""));
        let id = yard.put("unit", "line", 200.0, |fiz| {
            definition(fiz, false, "nothing");
            fiz.brakes.handle = kind;
        });
        yard.man(id, true);
        base_vehicle(
            &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state,
            false,
        );
        base_driver(yard.drivers.get_mut(id).expect("there"), false);
        (yard, id)
    };
    // the handle there, the force asked for and the train braked or not: whether the step given now waits
    let waits = |yard: &mut Yard, id, position, force, braked, given: bool| {
        let brakes = &mut yard
            .vehicles
            .fleet_mut()
            .vehicle_mut(id)
            .expect("there")
            .state
            .air
            .brakes;
        brakes.levers.handle_smooth = brakes.handle.position(position);
        brakes.ep_force = force;
        yard.with(id, |driver, scene| {
            driver.train.braked = braked;
            if given {
                driver.cue(scene, Hint::BrakeLap, 0.0);
            } else {
                driver.update_hints(scene);
            }
            driver.hints.has(Hint::BrakeLap)
        })
    };
    use HandlePosition::{Emergency, EpBrake, EpHold, EpRelease, FirstStep, FullService};
    let (mut yard, id) = unit(HandleKind::FVel6);
    assert!(waits(&mut yard, id, EpBrake, 0.0, true, true));
    assert!(waits(&mut yard, id, EpBrake, 0.0, true, false));
    assert!(!waits(&mut yard, id, EpHold, 0.0, true, false));
    // the brake only just applied
    assert!(waits(&mut yard, id, EpBrake, 1.0, false, true));
    // let go of altogether, and in ordinary driving: nothing to hold
    assert!(!waits(&mut yard, id, EpRelease, -1.0, false, false));
    assert!(!waits(&mut yard, id, EpRelease, -1.0, false, true));
    // braked with the pipe: held where the handle is, the position which holds the brake would let it go
    for position in [FirstStep, FullService, Emergency] {
        assert!(!waits(&mut yard, id, position, 0.0, true, true), "{position:?}");
    }
    for kind in [HandleKind::FV4a, HandleKind::MHZ_EN57] {
        let (mut yard, id) = unit(kind);
        assert!(!waits(&mut yard, id, EpBrake, 0.0, true, true), "{kind:?}");
    }
}

#[test]
fn a_step_given_again_is_kept_once_with_the_last_number() {
    let (mut yard, id) = train_in("nothing", false);
    let waiting = yard.with(id, |driver, scene| {
        driver.cue(scene, Hint::RadioChannel, 6.0);
        driver.cue(scene, Hint::RadioChannel, 7.0);
        driver.hints.iter().copied().collect::<Vec<_>>()
    });
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].parameter, 7.0);
    // and goes as soon as it is done
    yard.with(id, |driver, scene| {
        driver.service.radio_channel = 7;
        driver.update_hints(scene);
        assert_eq!(driver.hints, Hints::default());
    });
}

#[test]
fn a_person_is_told_and_the_computer_does_it() {
    let (mut yard, id) = train_in("occupied.24v on", false);
    let radio = |yard: &Yard| yard.vehicles.fleet().vehicle(id).expect("there").state.cab.radio;
    yard.with(id, |driver, scene| driver.cue(scene, Hint::RadioOn, 0.0));
    assert!(yard.driver(id).hints.has(Hint::RadioOn) && !radio(&yard));
    yard.with(id, |driver, scene| {
        driver.person = false;
        driver.cue(scene, Hint::RadioOn, 0.0);
        driver.update_hints(scene);
    });
    assert!(!yard.driver(id).hints.has(Hint::RadioOn) && radio(&yard));
}

#[test]
fn every_step_has_a_key_of_its_own() {
    let keys: std::collections::BTreeSet<_> = Hint::ALL.iter().map(|hint| hint.text_key()).collect();
    // the 109 of the original, and the one for a person as the conductor
    assert_eq!((Hint::ALL.len(), keys.len()), (110, 110));
}
