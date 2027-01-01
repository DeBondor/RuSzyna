// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/commands.cpp (RunCommand)
//! What a vehicle does with a command of the control cable.
//!
//! Each group of the commands is one function, asked in the order of the original. A group which knows the command does it
//! and sends it on with [`super::relay::send_ctrl_to_next`]; it returns whether that was done. A command which wasn't stays in
//! the vehicle and is tried again in its next step.
//!
//! The commands come from the other vehicles and from the events of a scenery, so their values can be any number. A switch is on
//! by exactly 1 here and by anything above 0 there, as in the original.

use rsz_brakes::BrakeDelays;
use rsz_core::End;
use rsz_vehicle_def::fiz::{AutoRelay, Couplings, DoorControl, EngineKind, Start, TrainKind};

use super::CommandResult;
use super::relay::send_ctrl_to_next;
use super::wire::WireCommand;
use crate::air::controls::table_pressure;
use crate::collisions::repair::rerail;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::{Damage, Operation, Relays, Scope, Side, TractionMode};
use crate::{air, body, doors, electrics, load, security, traction};

/// Does a command of the control cable in this vehicle, and sends it on along the couplings (`RunCommand`). The second value is
/// the direction it goes in. Returns whether it was done; one which wasn't is tried again in the next step.
pub fn run_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
    argument: &str,
) -> bool {
    type Group = fn(&mut Turn<'_, '_>, WireCommand, f64, f64, Couplings) -> Option<bool>;
    const GROUPS: [Group; 10] = [
        run_controller_command,
        run_relays_command,
        run_cab_command,
        run_brake_command,
        run_brake_equipment_command,
        run_auxiliaries_command,
        run_pumps_command,
        run_blowers_command,
        run_power_command,
        run_doors_command,
    ];
    GROUPS
        .iter()
        .find_map(|group| group(turn, command, value1, value2, couplings))
        .or_else(|| run_load_command(turn, command, value1, value2, argument))
        .unwrap_or(false)
}

/// Whether a command another part does for this one was done; one which isn't written yet wasn't.
pub(crate) fn done(result: CommandResult) -> bool {
    result.unwrap_or(false)
}

/// A value as the position of a controller, if it is one of 0 to `last`. An event of a scenery can give any number.
fn position(value: f64, last: i32) -> Option<i32> {
    let requested = value.floor();
    (requested >= 0.0 && requested <= f64::from(last)).then_some(requested as i32)
}

/// Whether the vehicle has any low voltage.
fn has_low_voltage(state: &VehicleState) -> bool {
    state.electrics.low_voltage.power_24v || state.electrics.low_voltage.power_110v
}

/// The controllers. None for a command of another group.
fn run_controller_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let control = &definition.fiz.control;
    let delays = positions::delays(definition, state);
    let controllers = &mut state.controllers;
    let since_switch = &mut state.traction.main.contactors.since_switch;
    match command {
        WireCommand::MainController => {
            // the emergency brake of the other vehicles isn't sent, they brake by the brake pipe
            let last = control
                .main_positions
                .saturating_sub(positions::emergency_positions(definition));
            if let Some(requested) = position(value1, last) {
                controllers.main = positions::from_coupled(definition, requested);
                let restarts = if controllers.waits_on_first {
                    *since_switch >= delays.initial && controllers.main == 1
                } else {
                    *since_switch > delays.up
                };
                if restarts {
                    *since_switch = 0.0;
                }
            }
        }
        WireCommand::SecondaryController => {
            if let Some(requested) = position(value1, control.second_positions) {
                controllers.second = requested;
                if *since_switch > delays.up {
                    *since_switch = 0.0;
                }
            }
        }
        // the power and the braking of induction motors as shares of the whole
        WireCommand::IntegratedController => controllers.integrated.effective = value1,
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The reverser, the automatic start and the current relays.
fn run_relays_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let own = turn.own();
    let state = own.state;
    match command {
        WireCommand::Direction => {
            // anything could come here from a scenery, and only the sign of it counts later
            state.controllers.direction = value1.floor() as i32;
            state.controllers.direction_absolute =
                state.controllers.direction.saturating_mul(state.cab.active);
        }
        WireCommand::AutoRelaySwitch => {
            state.controllers.auto_relay =
                value1 == 1.0 && own.definition.fiz.control.auto_relay == AutoRelay::Optional;
        }
        WireCommand::MaxCurrentSwitch => {
            done(traction::max_current_switch(turn, value1 == 1.0, Scope::Local));
        }
        // not sent on. Done also where the vehicle has the setting already or no such switch: one left waiting would set it back in
        // every step (MaSzyna-EU07/maszyna#1347)
        WireCommand::MinCurrentSwitch => {
            done(traction::min_current_switch(turn, value1 == 1.0));
            return Some(true);
        }
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The active cab and the speed control.
fn run_cab_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let own = turn.own();
    let state = own.state;
    match command {
        WireCommand::CabActivation => {
            // the direction has its sign changed by every vehicle standing the other way round. A vehicle prepared for hauling
            // takes no cab, the command only passes through it
            state.cab.active = match (value1 * value2) as i32 {
                cab @ (1 | -1) if !state.cab.pullee_mode => cab,
                _ => 0,
            };
            state.controllers.direction_absolute =
                state.controllers.direction.saturating_mul(state.cab.active);
            state.cab.master = false;
        }
        WireCommand::SpeedControl => {
            if own.definition.engine() == EngineKind::ElectricInductionMotor
                || own.definition.fiz.control.speed_control.present
            {
                state.controllers.speed_control.speed = f64::from(value1.round() as i32);
            }
        }
        WireCommand::SpeedControlParking => state.controllers.speed_control.parking = value1 != 0.0,
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The electropneumatic brake, the releaser and the emergency brake.
fn run_brake_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    match command {
        WireCommand::Brake => {
            let own = turn.own();
            let state = own.state;
            let emu = &own.definition.fiz.brakes.emu_dynamic;
            let brakes = &mut state.air.brakes;
            if value1 < 0.001 {
                brakes.electrodynamic.unit_works = true;
            }
            // the electropneumatic brake keeps off while the electrodynamic one of the unit works
            let too_fast = emu.ep_max_speed > 0.001 && state.body.speed > emu.ep_max_speed;
            let braked_by_motors =
                emu.ep_min_current > 0.001 && state.traction.motor_current.abs() > emu.ep_min_current;
            let kept_off = brakes.electrodynamic.unit_works && (too_fast || braked_by_motors);
            brakes.distributor.set_ep(if kept_off { 0.0 } else { value1 });
            state.traction.tuhex.stage = value1 as i32;
            state.traction.tuhex.active = state.traction.tuhex.stage > 0;
            // the original takes the pressures of the position of the driver's valve again here
            brakes.levers.table_pressure = table_pressure(own.definition, brakes.levers.handle);
            Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
        }
        // passes itself on
        WireCommand::BrakeReleaser => Some(done(air::brake_releaser(turn, (value1 + 0.5) as i64 != 0))),
        WireCommand::EmergencyBrake => Some(done(security::radiostop_switch(turn, value1.floor() == 1.0))),
        _ => None,
    }
}

/// The delay of the brake, the spring brake, the sand and the resonator of SHP.
fn run_brake_equipment_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let state = turn.state_mut();
    match command {
        WireCommand::BrakeDelay => {
            let brakes = &mut state.air.brakes;
            // the setting of another vehicle, or none this one has, stays undone although it goes on along the train
            let setting = u8::try_from(value1.floor() as i64)
                .ok()
                .and_then(BrakeDelays::from_bits)
                .filter(|setting| brakes.distributor.base_mut().set_delay(*setting));
            if let Some(setting) = setting {
                brakes.delay_setting = setting;
            }
            send_ctrl_to_next(turn, command, value1, value2, couplings);
            Some(setting.is_some())
        }
        WireCommand::SpringBrakeActivate => {
            if !has_low_voltage(state) {
                // done, and goes no further than the first vehicle without its voltage
                return Some(true);
            }
            state.air.brakes.spring.activate = value1 > 0.0;
            Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
        }
        // not sent on: the sand is strewn by the vehicle of the cab and the next one
        WireCommand::Sandbox => Some(body::sand::sandbox(turn, value1 == 1.0, Scope::Local)),
        WireCommand::CabSignal => {
            // an SHP event of the scenery acts while SHP does: not under the ETCS of the vehicle, but as its national system
            let protection = &mut state.security.protection;
            if protection.atp.shp_active() {
                protection.security.set_cab_signal();
            }
            Some(true)
        }
        _ => None,
    }
}

/// The heating, the converter, the battery and the compressor.
fn run_auxiliaries_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let starts = &definition.fiz.control.starts;
    let on = value1 > 0.0;
    match command {
        WireCommand::HeatingSwitch => electrics::heating_switch_local(turn, on),
        WireCommand::ConverterSwitch => {
            if starts.converter == Start::Manual {
                state.electrics.converter.allowed = on;
            }
        }
        WireCommand::BatterySwitch => {
            // the battery of a vehicle prepared for hauling stays off
            if starts.battery == Start::Manual && (!state.cab.pullee_mode || !on) {
                state.electrics.low_voltage.battery_on = on;
            }
        }
        WireCommand::CompressorSwitch => {
            done(air::compressor_switch(turn, value1 == 1.0, Scope::Local));
        }
        WireCommand::CompressorPreset => {
            let last = definition.fiz.air.compressor.preset_positions;
            state.air.supply.compressor.preset = (value1 as i32).max(0).min(last);
        }
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The pumps and the water heater of a diesel engine.
fn run_pumps_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let own = turn.own();
    let starts = &own.definition.fiz.control.starts;
    let diesel = &mut own.state.diesel;
    let on = value1 == 1.0;
    // a pump which starts by itself doesn't listen to the switches
    let manual = |start: Start| start != Start::Automatic;
    let water_pump_listens = starts.water_pump != Start::Battery;
    match command {
        WireCommand::WaterPumpBreakerSwitch => diesel.water_pump_breaker = on,
        WireCommand::WaterPumpSwitch if water_pump_listens => diesel.water_pump.enabled = on,
        WireCommand::WaterPumpSwitchOff if water_pump_listens => diesel.water_pump.disabled = on,
        WireCommand::WaterHeaterBreakerSwitch => diesel.water_heater.breaker = on,
        WireCommand::WaterHeaterSwitch => diesel.water_heater.enabled = on,
        // can only link circuits if the vehicle has more than one of them
        WireCommand::WaterCircuitsLinkSwitch if own.definition.fiz.diesel.heat.auxiliary_circuit => {
            diesel.water_circuits_link = on;
        }
        WireCommand::FuelPumpSwitch if manual(starts.fuel_pump) => diesel.fuel_pump.enabled = on,
        WireCommand::FuelPumpSwitchOff if manual(starts.fuel_pump) => diesel.fuel_pump.disabled = on,
        WireCommand::OilPumpSwitch if manual(starts.oil_pump) => diesel.oil_pump.enabled = on,
        WireCommand::OilPumpSwitchOff if manual(starts.oil_pump) => diesel.oil_pump.disabled = on,
        // nothing for this vehicle
        WireCommand::WaterPumpSwitch
        | WireCommand::WaterPumpSwitchOff
        | WireCommand::WaterCircuitsLinkSwitch
        | WireCommand::FuelPumpSwitch
        | WireCommand::FuelPumpSwitchOff
        | WireCommand::OilPumpSwitch
        | WireCommand::OilPumpSwitchOff => {}
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The blowers of the motors and the lights of the compartments.
fn run_blowers_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let own = turn.own();
    let starts = &own.definition.fiz.control.starts;
    let on = value1 == 1.0;
    // those worked by a switch; the others start by themselves. The original had it the wrong way round until
    // MaSzyna-EU07/maszyna#1371
    let blowers_listen = matches!(starts.motor_blowers, Start::Manual | Start::Mixed);
    let blowers = &mut own.state.traction.blowers;
    let lights_listen = starts.compartment_lights != Start::Automatic;
    let lights = &mut own.state.electrics.lights.compartments;
    match command {
        WireCommand::MotorBlowersFrontSwitch if blowers_listen => blowers[End::Front].enabled = on,
        WireCommand::MotorBlowersFrontSwitchOff if blowers_listen => blowers[End::Front].disabled = on,
        WireCommand::MotorBlowersRearSwitch if blowers_listen => blowers[End::Rear].enabled = on,
        WireCommand::MotorBlowersRearSwitchOff if blowers_listen => blowers[End::Rear].disabled = on,
        WireCommand::CompartmentLightsSwitch if lights_listen => lights.enabled = on,
        WireCommand::CompartmentLightsSwitchOff if lights_listen => lights.disabled = on,
        // nothing for this vehicle
        WireCommand::MotorBlowersFrontSwitch
        | WireCommand::MotorBlowersFrontSwitchOff
        | WireCommand::MotorBlowersRearSwitch
        | WireCommand::MotorBlowersRearSwitchOff
        | WireCommand::CompartmentLightsSwitch
        | WireCommand::CompartmentLightsSwitchOff => {}
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The bit of a command to a valve of a pantograph which names the rear end.
const PANTOGRAPH_REAR: i32 = 0x80;
/// The bit which tells that the command came from the front cab.
const PANTOGRAPH_FRONT_CAB: i32 = 0x40;

/// The end a command to a valve of a pantograph is meant for, with the order of the ends in the train taken into account
/// (`pantographValveEnd`).
fn pantograph_valve_end(
    definition: &VehicleDefinition,
    state: &VehicleState,
    bits: i32,
    direction: f64,
) -> End {
    let rear = bits & PANTOGRAPH_REAR != 0;
    let from_front_cab = bits & PANTOGRAPH_FRONT_CAB != 0;
    let keeps = matches!(definition.train_kind(), TrainKind::Emu | TrainKind::Et41);
    let sender = if direction == -1.0 { End::Rear } else { End::Front };
    let mut swapped = !keeps && state.couplers[sender].couplings.has(Couplings::CONTROL);
    if from_front_cab != (state.cab.active != -1) {
        swapped = !swapped;
    }
    if rear == swapped { End::Front } else { End::Rear }
}

/// The line breaker, the relays, the pantographs and the generator set.
fn run_power_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let number = value1 as i32;
    match command {
        WireCommand::MainSwitch => electrics::main_switch_local(turn, value1 > 0.0),
        WireCommand::RelayReset => {
            done(traction::relay_reset(
                turn,
                Relays((number & 0xff) as u8),
                Scope::Local,
            ));
        }
        WireCommand::PantographValve => {
            let end = pantograph_valve_end(turn.definition(), turn.state(), number, value2);
            let operation = number & !(PANTOGRAPH_REAR | PANTOGRAPH_FRONT_CAB);
            if let Some(operation) = Operation::from_number(operation) {
                done(electrics::operate_pantograph_valve(
                    turn,
                    end,
                    operation,
                    Scope::Local,
                ));
            }
        }
        WireCommand::PantographsValve => {
            if let Some(operation) = Operation::from_number(number) {
                done(electrics::operate_pantographs_valve(
                    turn,
                    operation,
                    Scope::Local,
                ));
            }
        }
        WireCommand::PantographsAllDown => {
            done(electrics::drop_all_pantographs(turn, value1 == 1.0, Scope::Local));
        }
        WireCommand::TractionMode => {
            let mode = if value1 > 0.5 {
                TractionMode::Genset
            } else {
                TractionMode::Catenary
            };
            done(traction::traction_mode_switch(turn, mode, Scope::Local));
        }
        WireCommand::GensetSwitch => {
            done(electrics::genset_switch(turn, value1 > 0.5, Scope::Local));
        }
        // for this vehicle only, as a scenery refuels it
        WireCommand::GensetFuel => return Some(done(electrics::genset_fuel(turn, value1))),
        WireCommand::LineCurrentLimit => {
            traction::set_line_current_limit(turn, value1);
            if value2 == 0.0 {
                // from a scenery, which has no direction to give: to both ends, by the control cables alone
                send_ctrl_to_next(turn, command, value1, 1.0, Couplings::CONTROL);
                return Some(send_ctrl_to_next(turn, command, value1, -1.0, Couplings::CONTROL));
            }
        }
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The sides of this vehicle a command names by the bits 1 and 2, seen along the way it goes.
fn sides_of(bits: i32, direction: f64) -> impl Iterator<Item = Side> {
    let left = if direction > 0.0 { 1 } else { 2 };
    [(Side::Right, 3 - left), (Side::Left, left)]
        .into_iter()
        .filter_map(move |(side, bit)| (bits & bit != 0).then_some(side))
}

/// The doors and the signal of departure.
fn run_doors_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> Option<bool> {
    let on = value1 == 1.0;
    match command {
        WireCommand::DoorPermit => {
            // below 0 the permit is taken back
            for side in sides_of((value1 as i32).saturating_abs(), value2) {
                doors::permit_doors_local(turn, side, value1 > 0.0);
            }
        }
        WireCommand::DoorOpen | WireCommand::DoorClose => {
            remote_doors(turn, command == WireCommand::DoorOpen, value1, value2);
        }
        WireCommand::DoorLock => turn.state_mut().doors.lock_enabled = on,
        WireCommand::DoorStep => turn.state_mut().doors.step_enabled = on,
        WireCommand::DoorMode => turn.state_mut().doors.remote_only = on,
        WireCommand::DepartureSignal => turn.state_mut().cab.departure_signal = on,
        _ => return None,
    }
    Some(send_ctrl_to_next(turn, command, value1, value2, couplings))
}

/// The doors opened or closed from afar on the sides the command names, unless they are only worked at the door
/// (`DoorRemoteCommand`).
fn remote_doors(turn: &mut Turn<'_, '_>, open: bool, value1: f64, value2: f64) {
    let own = turn.own();
    let doors = &own.definition.fiz.doors;
    let control = if open {
        doors.open_control
    } else {
        doors.close_control
    };
    let remote = matches!(
        control,
        DoorControl::Conductor | DoorControl::Driver | DoorControl::Mixed
    );
    if !remote || !has_low_voltage(own.state) {
        return;
    }
    for side in sides_of(value1 as i32, value2) {
        let door = &mut own.state.doors.sides[side];
        door.remote_open = open;
        door.remote_close = !open;
    }
}

/// The load and the damage, which only the events of a scenery ask for; neither goes along the train. The argument is the kind
/// of the load.
fn run_load_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    argument: &str,
) -> Option<bool> {
    match command {
        WireCommand::Load | WireCommand::Unload => Some(load::exchange_by_command(
            turn,
            command == WireCommand::Load,
            value2,
            argument,
        )),
        WireCommand::SetDamage => Some(set_damage(turn, value1, value2)),
        _ => None,
    }
}

/// The damage a scenery sets (the second value 1) or takes away (-1). Returns whether that changed anything
/// (`RunDamageCommand`).
fn set_damage(turn: &mut Turn<'_, '_>, value1: f64, value2: f64) -> bool {
    let number = value1.floor() as i32;
    let damage = &mut turn.state_mut().body.damage;
    let derailed = damage.has(Damage::DERAILED);
    // a number below 0 does the opposite of what is asked, as the flags of the original do
    let number = if value2 == 1.0 {
        number
    } else if value2 == -1.0 {
        number.saturating_neg()
    } else {
        return false;
    };
    // the bits past those of the damage name nothing
    let bits = Damage((number.unsigned_abs() & 0xffff) as u16);
    let changed = if number > 0 {
        damage.insert(bits)
    } else {
        // only where all of it is there
        let all = number < 0 && damage.has(bits);
        if all {
            damage.remove(bits);
        }
        all
    };
    // taking the derailment off puts the vehicle back on the rails, with what the criteria of derailment held
    if value2 == -1.0 && derailed && !damage.has(Damage::DERAILED) {
        rerail(turn);
    }
    changed
}
