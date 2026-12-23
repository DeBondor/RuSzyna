// SPDX-License-Identifier: MPL-2.0
//! This part against the original itself: trains of the vehicles of its unit tests and of variants of them, put by the dice
//! into any state, with one step or command of this part after another given to them. `differential.cpp` does the same with
//! the original, and both have to leave the same bits in every field, in all the vehicles of a train.
//!
//! To repeat the numbers below, run the test with `RSZ_TRACE_DIR` set, build the C++ file with the original and run it in
//! that folder. A train which differs is written out with its number in `RSZ_TRACE_TRAIN`, and as the argument of the
//! program.

use std::fmt::Write as _;
use std::path::PathBuf;

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use super::field_shunting::{self, FieldShunting};
use super::originals::Original;
use super::*;
use crate::commands::CommandResult;
use crate::commands::relay::PendingCommand;
use crate::electrics;
use crate::electrics::state::{GensetFault, PantographValve};
use crate::event::{Event, VehicleSound};
use crate::fleet::Turn;
use crate::rig::Rig;
use crate::state::VehicleState;
use crate::types::{Damage, Faults, LampSet, Operation, Scope, Side, TractionMode};
use crate::vehicle::Placement;

/// How often each train is put into new states, another number of times with `RSZ_TRACE_CASES`.
const CASES: usize = 40;

/// The same numbers in both languages (splitmix64).
struct Dice {
    state: u64,
    health: f64,
}

impl Dice {
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, count: i32) -> i32 {
        if count > 0 {
            (self.next() % count as u64) as i32
        } else {
            0
        }
    }

    fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(list.len() as i32) as usize]
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn coin(&mut self) -> bool {
        self.below(2) == 1
    }

    fn good(&mut self) -> bool {
        self.unit() < self.health
    }

    fn bad(&mut self) -> bool {
        !self.good()
    }

    /// A value of a range, its ends often.
    fn mixed(&mut self, low: f64, high: f64) -> f64 {
        match self.below(4) {
            0 => low,
            1 => high,
            _ => low + (high - low) * self.unit(),
        }
    }

    fn rarely(&mut self, low: f64, high: f64) -> f64 {
        if self.coin() { self.mixed(low, high) } else { 0.0 }
    }

    fn scope(&mut self) -> Scope {
        self.pick(&[Scope::Local, Scope::Unit, Scope::Consist])
    }
}

#[derive(Default)]
struct Text(String);

impl Text {
    fn add(&mut self, value: f64) {
        let text = &mut self.0;
        if value.is_nan() {
            text.push_str("nan ");
        } else if value == 0.0 {
            text.push_str("0 ");
        } else if value.abs() < 1e15 && value == value.trunc() {
            let _ = write!(text, "{} ", value as i64);
        } else {
            let _ = write!(text, "{:016x} ", value.to_bits());
        }
    }

    fn numbers(&mut self, values: &[f64]) {
        values.iter().for_each(|value| self.add(*value));
    }

    fn whole(&mut self, values: &[i32]) {
        values.iter().for_each(|value| self.add(f64::from(*value)));
    }

    fn flags(&mut self, values: &[bool]) {
        values
            .iter()
            .for_each(|value| self.0.push_str(if *value { "1 " } else { "0 " }));
    }
}

fn set_valve(valve: &mut PantographValve, dice: &mut Dice) {
    valve.enabled = dice.coin();
    valve.disabled = dice.coin();
    valve.active = dice.coin();
}

fn set_controllers(definition: &VehicleDefinition, state: &mut VehicleState, dice: &mut Dice) {
    let control = &definition.fiz.control;
    let controllers = &mut state.controllers;
    controllers.main = dice.below(control.main_positions + 1);
    controllers.second = if dice.coin() {
        0
    } else {
        dice.below(control.second_positions + 1)
    };
    controllers.main_actual = if dice.coin() {
        controllers.main
    } else {
        dice.below(control.main_positions + 1)
    };
    controllers.second_actual = if dice.coin() { controllers.second } else { dice.below(4) };
    controllers.direction = dice.below(3) - 1;
    let cabs = [-1, 0, 1, 1];
    state.cab.active = dice.pick(&cabs);
    state.cab.occupied = dice.pick(&cabs);
    state.cab.master = dice.good();
    // the original never comes back from a train brake on the controller of a cab nobody drives from
    if control.universal.integrated_pneumatic_brake && state.cab.active == 0 {
        state.cab.occupied = 1;
    }
    controllers.direction_absolute = controllers.direction * state.cab.active;
    controllers.waits_on_first = dice.coin();
    controllers.auto_relay = dice.coin();
    controllers.shunt_mode = dice.bad();
    let integrated = &mut controllers.integrated;
    integrated.demand = dice.rarely(-1.0, 1.0);
    integrated.effective = dice.mixed(-1.0, 1.0);
    integrated.analog = dice.rarely(0.0, 1.0);
    integrated.step_progress = dice.rarely(0.0, 0.1);
    integrated.local_brake = dice.mixed(0.0, 1.0);
    let unit = &mut controllers.speed_control;
    unit.active = dice.coin();
    unit.manual_override = dice.coin();
    unit.brake_intervention = dice.coin();
    unit.intervention_braking = dice.coin();
    unit.intervention_releasing = dice.coin();
    unit.standby = dice.coin();
    unit.parking = dice.coin();
    unit.desired_power = dice.mixed(0.0, 1.0);
    unit.speed = dice.mixed(0.0, 160.0);
    unit.limit = dice.mixed(-1.0, 1.0);
    unit.integral = dice.mixed(-1.0, 1.0);
    state.cab.pullee_mode = dice.bad();
}

fn set_circuit(definition: &VehicleDefinition, state: &mut VehicleState, dice: &mut Dice) {
    let series = &definition.fiz.series;
    let traction = &mut state.traction;
    let main = &mut traction.main;
    main.line_breaker.closed = dice.coin();
    main.line_breaker.init_countdown = dice.mixed(-0.1, 0.5);
    main.contactors.closed = dice.coin();
    main.contactors.forced_open = dice.bad();
    main.contactors.since_switch = dice.mixed(0.0, 3.0);
    main.relays.undervoltage_holds = dice.good();
    main.relays.overvoltage_holds = dice.good();
    main.relays.ground_holds = dice.good();
    main.relays.pressure_switch = dice.coin();
    main.relays.pipe_tripped = dice.coin();
    traction.motor_current = dice.mixed(-300.0, 300.0);
    traction.total_current = dice.mixed(-1000.0, 1000.0);
    traction.line_current = dice.mixed(0.0, 200.0);
    traction.min_current = if dice.coin() {
        series.min_current_high
    } else {
        series.min_current_low
    };
    traction.max_current = if dice.coin() {
        series.max_current_high
    } else {
        series.max_current_low
    };
    traction.engine_voltage = dice.mixed(0.0, 3000.0);
    traction.resistors_on = dice.coin();
    traction.fuse_blown = dice.bad();
    traction.revolutions = dice.mixed(-20.0, 30.0);
    for end in End::BOTH {
        let blower = &mut traction.blowers[end];
        blower.enabled = dice.coin();
        blower.disabled = dice.bad();
        blower.active = dice.coin();
    }
    if let Some(motor) = &mut traction.induction {
        motor.state.line_current = dice.mixed(-200.0, 200.0);
        motor.force_share = dice.mixed(-0.2, 1.2);
    }
}

fn set_surroundings(state: &mut VehicleState, dice: &mut Dice) {
    let air = &mut state.air;
    air.brake_pipe.pressure = dice.mixed(2.0, 5.4);
    air.main_pipe.pressure = dice.mixed(0.0, 9.0);
    air.brakes.cylinder_pressure = dice.mixed(0.0, 4.0);
    air.brakes.control_reservoir_pressure = dice.mixed(0.0, 5.0);
    air.brakes.electrodynamic.on = dice.coin();
    air.brakes.spring.active = dice.bad();
    air.brakes.pipe_lock.locked = dice.bad();
    air.brakes.levers.independent = dice.rarely(0.0, 1.0);
    air.supply.main_reservoir_pressure = dice.mixed(0.0, 9.0);
    state.body.speed = dice.rarely(0.0, 160.0);
    state.body.since_switching = dice.mixed(0.0, 3.0);
    state.body.damage = if dice.good() { Damage(0) } else { Damage::DERAILED };
    let fault = 1 << dice.below(6);
    state.body.faults = Faults(if dice.good() { 0 } else { fault });
    state.doors.sides[Side::Left].open_permit = dice.bad();
    state.doors.sides[Side::Right].open_permit = dice.bad();
    state.diesel.engine.startup_requested = dice.bad();
    state.diesel.water_pump.enabled = dice.coin();
    state.diesel.water_pump.active = dice.coin();
    state.diesel.fuel_pump.enabled = dice.coin();
    state.diesel.fuel_pump.active = dice.coin();
}

fn set_electrics(definition: &VehicleDefinition, state: &mut VehicleState, dice: &mut Dice) {
    let electrics = &mut state.electrics;
    let low = &mut electrics.low_voltage;
    low.battery_on = dice.good();
    low.battery_voltage = electrics::battery::nominal_battery_voltage(definition) * dice.mixed(0.6, 1.0);
    low.power_110v = dice.coin();
    low.power_24v = dice.good();
    low.voltage_24v = if low.power_24v { low.battery_voltage } else { 0.0 };
    let converter = &mut electrics.converter;
    converter.allowed = dice.coin();
    converter.allowed_locally = dice.good();
    converter.running = dice.coin();
    converter.overloaded = dice.bad();
    converter.start_delay = dice.rarely(0.0, 0.3);
    for end in End::BOTH {
        let pantograph = &mut electrics.pantographs[end];
        set_valve(&mut pantograph.valve, dice);
        pantograph.active = dice.coin();
    }
    let air = &mut electrics.pantograph_air;
    set_valve(&mut air.valve, dice);
    air.volume = dice.mixed(0.05, 0.6);
    air.pressure = dice.mixed(3.0, 5.0);
    air.compressor_running = dice.coin();
    air.connected_to_main = dice.coin();
    air.pressure_switch = dice.coin();
    air.pressure_lock = dice.bad();
    electrics.pantograph_circuit.supply_voltage = dice.rarely(0.0, 3600.0);
    electrics.pantograph_circuit.all_down = dice.bad();
    let genset = &mut electrics.genset;
    genset.enabled = dice.coin();
    genset.disabled = dice.bad();
    genset.active = dice.coin();
    genset.cranking = dice.coin();
    genset.timer = dice.mixed(0.0, 10.0);
    genset.target = dice.mixed(0.0, 30.0);
    genset.fuel_level = dice.mixed(0.0, 0.001);
    genset.fault = if dice.bad() {
        GensetFault::Fuel
    } else {
        GensetFault::None
    };
    genset.revolutions = dice.mixed(0.0, 30.0);
    genset.voltage = dice.mixed(0.0, 3000.0);
    genset.output = dice.mixed(0.0, 500.0);
    genset.fuel_flow = dice.mixed(0.0, 100.0);
    genset.fuel_used = dice.mixed(0.0, 10.0);
    let on_genset = dice.coin();
    electrics.traction_mode = if definition.fiz.power.genset.is_some() && on_genset {
        TractionMode::Genset
    } else {
        TractionMode::Catenary
    };
    electrics.circuits.v24.current = dice.mixed(0.0, 20.0);
    electrics.circuits.v110.current = dice.mixed(0.0, 20.0);
    electrics.heating.on = dice.coin();
    electrics.heating.allowed = dice.coin();
    electrics.heating.generator_voltage = dice.mixed(-3000.0, 3000.0);
    let lights = &mut electrics.lights;
    lights.lit[End::Front] = LampSet(dice.below(128) as u16);
    lights.lit[End::Rear] = LampSet(dice.below(128) as u16);
    lights.dimmer = dice.below(5) - 1;
    lights.compartments.enabled = dice.coin();
    lights.compartments.disabled = dice.coin();
    lights.compartments.active = dice.coin();
    lights.compartment_dimming = if dice.coin() { 1.0 } else { 0.5 };
    for end in End::BOTH {
        let lines = &mut state.couplers[end].power;
        for power in [&mut lines.high, &mut lines.v110, &mut lines.v24] {
            power.current = dice.mixed(0.0, 50.0);
            power.voltage = dice.mixed(0.0, 3000.0);
            power.local = dice.coin();
            power.live = dice.coin();
        }
    }
}

fn set_vehicle(rig: &mut Rig, id: VehicleId, dice: &mut Dice) {
    dice.health = dice.pick(&[0.5, 0.9, 0.98, 1.0]);
    let vehicle = rig.vehicle_mut(id);
    let definition = std::sync::Arc::clone(vehicle.definition());
    let state = &mut vehicle.state;
    set_controllers(&definition, state, dice);
    set_circuit(&definition, state, dice);
    set_surroundings(state, dice);
    set_electrics(&definition, state, dice);
    state.pending_command = PendingCommand::default();
    state.outbox.take_events();
}

fn write_controllers(state: &VehicleState, text: &mut Text) {
    let controllers = &state.controllers;
    text.whole(&[
        controllers.main,
        controllers.second,
        controllers.main_actual,
        controllers.second_actual,
        controllers.direction,
        controllers.direction_absolute,
    ]);
    text.flags(&[
        controllers.waits_on_first,
        controllers.auto_relay,
        controllers.shunt_mode,
    ]);
    let integrated = &controllers.integrated;
    text.numbers(&[
        integrated.demand,
        integrated.effective,
        integrated.step_progress,
        integrated.local_brake,
    ]);
    let unit = &controllers.speed_control;
    text.flags(&[
        unit.active,
        unit.standby,
        unit.parking,
        unit.intervention_braking,
        unit.intervention_releasing,
    ]);
    text.numbers(&[unit.desired_power, unit.speed, unit.limit, unit.integral]);
}

fn write_circuit(state: &mut VehicleState, text: &mut Text) {
    let traction = &state.traction;
    let main = &traction.main;
    text.flags(&[main.line_breaker.closed]);
    text.numbers(&[main.line_breaker.init_countdown]);
    text.flags(&[main.contactors.closed]);
    text.numbers(&[main.contactors.since_switch]);
    let relays = &main.relays;
    text.flags(&[
        relays.undervoltage_holds,
        relays.overvoltage_holds,
        relays.ground_holds,
        relays.pressure_switch,
        relays.pipe_tripped,
    ]);
    text.numbers(&[traction.motor_current, traction.total_current, traction.line_current]);
    text.flags(&[traction.resistors_on, state.air.brakes.electrodynamic.on]);
    text.whole(&[state.air.brakes.levers.handle]);
    text.flags(&[state.air.supply.compressor.allowed]);
    text.numbers(&[state.body.since_switching]);
    let diesel = &state.diesel;
    text.flags(&[
        diesel.engine.startup_requested,
        diesel.water_pump.active,
        diesel.fuel_pump.active,
    ]);
    text.numbers(&[diesel.engine.fill]);
    text.flags(&[
        traction.fuse_blown,
        main.contactors.forced_open,
        traction.blowers[End::Front].active,
        traction.blowers[End::Rear].active,
    ]);
    let events = state.outbox.take_events();
    let heard = |wanted| {
        events
            .iter()
            .any(|event| matches!(event, Event::Sound { sound, .. } if *sound == wanted))
    };
    text.flags(&[
        heard(VehicleSound::Relay),
        heard(VehicleSound::Parallel),
        heard(VehicleSound::ShuntField),
        events
            .iter()
            .any(|event| matches!(event, Event::Sound { loud: true, .. })),
    ]);
}

fn write_electrics(state: &VehicleState, text: &mut Text) {
    let electrics = &state.electrics;
    let low = &electrics.low_voltage;
    text.flags(&[low.battery_on]);
    text.numbers(&[low.battery_voltage]);
    text.flags(&[low.power_110v, low.power_24v]);
    text.numbers(&[low.voltage_24v]);
    let converter = &electrics.converter;
    text.flags(&[
        converter.allowed,
        converter.allowed_locally,
        converter.running,
        converter.overloaded,
    ]);
    text.numbers(&[converter.start_delay]);
    for end in End::BOTH {
        let pantograph = &electrics.pantographs[end];
        let valve = &pantograph.valve;
        text.flags(&[valve.enabled, valve.disabled, valve.active, pantograph.active]);
    }
    let air = &electrics.pantograph_air;
    text.flags(&[air.valve.enabled, air.valve.disabled, air.valve.active]);
    text.numbers(&[air.volume, air.pressure]);
    text.flags(&[
        air.compressor_running,
        air.pressure_switch,
        air.pressure_lock,
        electrics.pantograph_circuit.all_down,
    ]);
    let genset = &electrics.genset;
    text.flags(&[genset.enabled, genset.active, genset.cranking]);
    text.numbers(&[genset.timer, genset.target, genset.fuel_level]);
    text.flags(&[genset.fault == GensetFault::Fuel]);
    text.numbers(&[
        genset.revolutions,
        genset.voltage,
        genset.output,
        genset.fuel_flow,
        genset.fuel_used,
    ]);
    let circuits = &electrics.circuits;
    text.numbers(&[
        circuits.v24.voltage,
        circuits.v24.current,
        circuits.v110.voltage,
        circuits.v110.current,
    ]);
    text.flags(&[electrics.heating.on, electrics.heating.allowed]);
    text.numbers(&[electrics.heating.generator_voltage]);
    let lights = &electrics.lights;
    text.whole(&[lights.dimmer]);
    let compartments = &lights.compartments;
    text.flags(&[
        compartments.enabled,
        compartments.disabled,
        compartments.active,
    ]);
    text.numbers(&[f64::from(lights.compartment_intensity)]);
    for end in End::BOTH {
        let lines = &state.couplers[end].power;
        for power in [&lines.high, &lines.v110, &lines.v24] {
            text.numbers(&[power.current, power.voltage]);
            text.flags(&[power.local, power.live]);
        }
    }
}

fn done(result: CommandResult) -> bool {
    result.expect("a command of this part")
}

fn control(turn: &mut Turn<'_, '_>, dice: &mut Dice, text: &mut Text, what: i32, dt: f64) -> bool {
    let speeds = [1, 1, 1, 2, 3, 0];
    match what {
        0 => done(inc_main_ctrl(turn, dice.pick(&speeds))),
        1 => done(dec_main_ctrl(turn, dice.pick(&speeds))),
        2 => done(inc_scnd_ctrl(turn, dice.pick(&speeds))),
        3 => done(dec_scnd_ctrl(turn, dice.pick(&speeds))),
        4 => done(auto_relay_switch(turn, dice.coin())),
        5 => auto_relay_check(turn),
        6 => motor_connectors_check(turn),
        9 => done(speed_ctrl_switch(turn, dice.coin())),
        13 => done(speed_ctrl_power_inc(turn)),
        14 => done(speed_ctrl_power_dec(turn)),
        // the original returns nothing from these
        _ => {
            match what {
                // of a vehicle without a controller the original makes a demand which isn't a number, 0 by 0
                7 if turn.definition().fiz.control.main_positions == 0 => {}
                7 => check_eimic(turn, dt),
                8 => check_speed_ctrl(turn, dt),
                10 => drop(speed_ctrl_button(turn, dice.below(10) as usize)),
                11 => drop(speed_ctrl_inc(turn)),
                12 => drop(speed_ctrl_dec(turn)),
                _ => ask_controllers(turn, dice, text),
            }
            false
        }
    }
}

fn ask_controllers(turn: &mut Turn<'_, '_>, dice: &mut Dice, text: &mut Text) {
    let (definition, state) = (turn.definition(), turn.state());
    text.flags(&[
        positions::is_no_power(definition, state),
        positions::is_actual_no_power(definition, state),
        positions::is_max_power(definition, state),
    ]);
    text.whole(&[
        positions::no_power(definition),
        positions::power_position(definition, state),
    ]);
    text.flags(&[positions::is_emergency(definition, state)]);
    text.whole(&[positions::for_coupled(definition, state)]);
    text.flags(&[positions::is_second_locked(definition, state)]);
    text.whole(&[positions::virtual_second(definition, state)]);
    text.flags(&[
        positions::is_second_no_power(definition, state),
        positions::is_second_max_power(definition, state),
    ]);
    text.whole(&[match field_shunting::of_diesel_electric(definition, state) {
        FieldShunting::Manual => 0,
        FieldShunting::Automatic => 1,
        FieldShunting::Off => 2,
    }]);
    let delays = positions::delays(definition, state);
    text.numbers(&[delays.initial, delays.up, delays.down]);
    let mut switch = state.controllers.disconnector.clone();
    switch.switch(definition, dice.coin());
    let position = dice.below(definition.fiz.control.main_positions + 1);
    let fitted = disconnector::is_available(definition) || disconnector::has_rows(definition);
    if definition.engine() != EngineKind::DieselElectric || !fitted {
        // the original puts the rows of both lists together only for these
        return;
    }
    let row = switch.row(definition, position);
    text.flags(&[switch.on]);
    text.whole(&[
        switch.powered_axles,
        switch.generator_position(definition, position),
    ]);
    text.numbers(&[row.rpm, row.power, row.max_voltage, row.max_current]);
}

fn electric(turn: &mut Turn<'_, '_>, dice: &mut Dice, text: &mut Text, what: i32, dt: f64) -> bool {
    let operations = [
        Operation::None,
        Operation::Enable,
        Operation::Disable,
        Operation::EnableOn,
        Operation::EnableOff,
        Operation::DisableOn,
        Operation::DisableOff,
    ];
    let result = match what {
        13..=19 | 23 => {
            let on = dice.coin();
            let scope = dice.scope();
            match what {
                13 => electrics::battery_switch(turn, on, scope),
                14 => electrics::compartment_lights_switch(turn, on, scope),
                15 => electrics::compartment_lights_switch_off(turn, on, scope),
                16 => electrics::main_switch(turn, on, scope),
                17 => electrics::converter_switch(turn, on, scope),
                18 => electrics::heating_switch(turn, on, scope),
                19 => electrics::genset_switch(turn, on, scope),
                _ => electrics::drop_all_pantographs(turn, on, scope),
            }
        }
        20 => electrics::genset_fuel(turn, dice.mixed(-10.0, 1000.0)),
        21 => {
            let operation = dice.pick(&operations);
            electrics::operate_pantographs_valve(turn, operation, dice.scope())
        }
        22 => {
            let end = if dice.coin() { End::Rear } else { End::Front };
            let operation = dice.pick(&operations);
            electrics::operate_pantograph_valve(turn, end, operation, dice.scope())
        }
        24 => electrics::step_dimmer_position(turn, dice.below(5) - 2),
        _ => {
            match what {
                0 => electrics::update_pantograph_volume(turn, dt),
                1 => electrics::pantograph_air::pantograph_pressure_switch_check(turn),
                2 => electrics::update_battery_voltage(turn, dt),
                3 => electrics::mains_check(turn, dt),
                4 => electrics::low_voltage_power_check(turn, dt),
                5 => electrics::power_couplers_check(turn, Couplings::HIGH_VOLTAGE),
                6 => electrics::power_couplers_check(turn, Couplings::POWER_110V),
                7 => electrics::power_couplers_check(turn, Couplings::POWER_24V),
                8 => electrics::converter_check(turn, dt),
                9 => electrics::heating_check(turn, dt),
                10 => electrics::pantographs_check(turn, dt),
                11 => electrics::genset_check(turn, dt),
                12 => electrics::lights_check(turn, dt),
                _ => ask_electrics(turn, text),
            }
            Ok(false)
        }
    };
    done(result)
}

fn ask_electrics(turn: &mut Turn<'_, '_>, text: &mut Text) {
    use electrics::{lights, main_switch, sources};
    let (definition, state) = (turn.definition(), turn.state());
    text.numbers(&[
        electrics::trainset_voltage(turn, Couplings::HIGH_VOLTAGE),
        electrics::trainset_voltage(turn, Couplings::HEATING),
        electrics::trainset_voltage(turn, Couplings::POWER_110V),
        electrics::trainset_voltage(turn, Couplings::POWER_24V),
        electrics::trainset_voltage(turn, Couplings::POWER_110V.with(Couplings::POWER_24V)),
        electrics::trainset_high_voltage(turn),
        sources::traction_source_voltage(state),
        electrics::traction_supply_voltage(turn),
        electrics::traction_supply_min_voltage(turn),
        electrics::genset_traction_power_limit(turn),
        electrics::engine_source_voltage(turn),
    ]);
    text.flags(&[electrics::main_circuit_powered(turn)]);
    text.numbers(&[
        electrics::catenary_current(turn),
        sources::induction_braking_factor(state),
    ]);
    text.flags(&[main_switch::emergency_brake_holds_main_off(definition, state)]);
    let genset = &state.electrics.genset;
    let absent = rsz_vehicle_def::fiz::Genset::default();
    let fitted = definition.fiz.power.genset.as_ref().unwrap_or(&absent);
    text.numbers(&[genset.available_power(fitted)]);
    text.flags(&[genset.has_fuel(fitted), genset.fuel_reserve(fitted)]);
    text.numbers(&[
        genset.load(fitted),
        genset.sound_rpm(),
        genset.sound_share(fitted),
        genset.rise(fitted),
        genset.smoke_fill(fitted),
        genset.smoke_load(fitted),
    ]);
    let position = lights::dimmer_position(definition, state);
    text.flags(&[position.off, position.dimmed, position.high_beam]);
    for preset in -1..6 {
        let light = lights::preset_cab_light(definition, preset);
        text.flags(&[
            light.is_some(),
            light.is_some_and(|light| light.on),
            light.is_some_and(|light| light.dimmed),
        ]);
    }
}

/// The vehicles of the unit tests of the original.
fn vehicles() -> Option<Vec<Original>> {
    let folder = PathBuf::from(std::env::var_os("RSZ_CPP_DIR")?).join("tests/unit/data");
    let mut names = Vec::new();
    let mut folders = vec![folder.join("fiz")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("the definitions of the original") {
            let path = entry.expect("a file").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "json") {
                names.push(path.with_extension("").to_string_lossy().replace('\\', "/"));
            }
        }
    }
    names.sort_unstable();
    let mut list: Vec<_> = names
        .iter()
        .filter_map(|name| Original::fiz(name.split_once("/data/fiz/")?.1))
        .collect();
    for name in ["cab_vehicle", "diesel_electric", "diesel_shunter", "sm31_book", "wagon"] {
        list.push(Original::load(name)?);
    }
    Some(list)
}

/// What the variants change: the section, the key, and the values it is given.
const CHANGES: &[(&str, &str, &[&str])] = &[
    ("Cntrl", "MainInitTime", &["0", "0.1", "0.5"]),
    ("Cntrl", "MainStart", &["Manual", "Automatic"]),
    ("Cntrl", "PantRequiresMain", &["Yes", "No"]),
    ("Cntrl", "EmergencyBrakeMainOff", &["0", "3.5"]),
    ("Cntrl", "BatteryStart", &["Manual", "Automatic", "Disabled"]),
    (
        "Cntrl",
        "ConverterStart",
        &["Manual", "Automatic", "Disabled", "Direction"],
    ),
    ("Cntrl", "ConverterStartDelay", &["0", "0.2"]),
    ("Cntrl", "ConverterOverloadWhenMainIsOff", &["Yes", "No"]),
    ("Cntrl", "ConverterOverloadRelayStart", &["Manual", "Converter"]),
    ("Cntrl", "PantCompressorStart", &["Manual", "Automatic", "Mixed"]),
    ("Cntrl", "PantAutoValve", &["Yes", "No"]),
    ("Cntrl", "PantEPValveStart", &["Manual", "Automatic", "Mixed"]),
    ("Cntrl", "PantEPValveSpring", &["Yes", "No"]),
    ("Cntrl", "PantValveStart", &["Manual", "Automatic", "Mixed"]),
    ("Cntrl", "PantValveSpring", &["Yes", "No"]),
    ("Cntrl", "PantValveSolenoid", &["Yes", "No"]),
    ("Cntrl", "GensetStart", &["Manual", "Automatic"]),
    ("Cntrl", "CompartmentLightsStart", &["Manual", "Automatic"]),
    ("Cntrl", "GroundRelayStart", &["Manual", "Automatic"]),
    (
        "Cntrl",
        "LineContactorsInterlock",
        &["None", "Converter", "MotorBlowers"],
    ),
    ("Cntrl", "AutoRelay", &["Yes", "No", "Optional"]),
    ("Cntrl", "CoupledCtrl", &["Yes", "No"]),
    ("Cntrl", "Camshaft", &["Yes", "No"]),
    ("Cntrl", "ScndCtrlResistiveLock", &["Yes", "No"]),
    ("Cntrl", "FSCircuit", &["0", "1"]),
    ("Cntrl", "BackwardsBranchesAllowed", &["1", "2"]),
    ("Cntrl", "FieldShuntSwitch", &["Yes", "No"]),
    ("Cntrl", "EIMCtrlType", &["0", "1", "2", "3"]),
    ("Cntrl", "EIMCtrlAddZeros", &["Yes", "No"]),
    ("Cntrl", "EIMCtrlEmergency", &["Yes", "No"]),
    ("Cntrl", "EIMCtrlMainEmergency", &["Yes", "No"]),
    ("SpeedControl", "SpeedCtrl", &["Yes", "No"]),
    ("SpeedControl", "SpeedCtrlATOF", &["0", "1", "2", "3"]),
    ("UCList", "CtrlValStep", &["0", "0.1", "0.25"]),
    ("UCList", "IntegratedBrake", &["Yes", "No"]),
    ("UCList", "IntegratedLocBrake", &["Yes", "No"]),
    ("Engine", "PressureSwitchBrakeCylinder", &["Yes", "No"]),
    ("Engine", "PressureSwitchOff", &["3.0", "3.6"]),
    ("Engine", "PressureSwitchOn", &["3.6", "4.5"]),
    ("Engine", "PressureSwitchExcitation", &["Yes", "No"]),
];

const GENSET: [(&str, &str); 9] = [
    ("GensetPower", "500"),
    ("GensetVoltage", "1800"),
    ("GensetIdleRPM", "700"),
    ("GensetMaxRPM", "1500"),
    ("GensetStartTime", "4"),
    ("GensetSpinUpTime", "2"),
    ("GensetPmaxRatio", "0.85"),
    ("GensetNomFuelConsRate", "210"),
    ("GensetFuelCapacity", "800"),
];

/// Each vehicle as it is, and three times with a part of the keys above changed.
fn definitions() -> Option<Vec<Original>> {
    let plain = vehicles()?;
    let mut dice = Dice {
        state: 42,
        health: 1.0,
    };
    let mut all = plain.clone();
    for _ in 0..3 {
        for original in &plain {
            let mut variant = original.clone();
            for (section, key, values) in CHANGES {
                if dice.below(3) > 0 {
                    // a section the vehicle hasn't would be one more reason to be another vehicle
                    continue;
                }
                let value = dice.pick(values);
                // without the list of its positions this controller makes the original read past the end of its table
                let listed = variant.has("UCList");
                if listed || (*section != "UCList" && (*key, value) != ("EIMCtrlType", "3")) {
                    variant = variant.set(section, key, value);
                }
            }
            if dice.coin() {
                let mut with_genset = variant.clone();
                for (key, value) in GENSET {
                    with_genset = with_genset.set("Power", key, value);
                }
                // the original takes it, and its start with it, away from any vehicle but one with induction motors
                if with_genset.definition().fiz.power.genset.is_some() {
                    variant = with_genset;
                }
            }
            all.push(variant);
        }
    }
    Some(all)
}

struct Train {
    rig: Rig,
    ids: [VehicleId; 3],
    /// The end of the last vehicle which faces the others.
    faces: End,
}

impl Train {
    fn new(all: &[Original], number: usize) -> Self {
        let mut rig = Rig::new();
        let turned = number % 2 == 1;
        let mut place = |original: &Original, name: &str, turned: bool| {
            let placement = Placement {
                cab: 1,
                ..Placement::default()
            };
            rig.add(name, original.definition(), &placement, 0.0, turned)
        };
        let ids = [
            place(&all[number], "a", false),
            place(&all[number], "b", false),
            place(&all[(number * 7 + 3) % all.len()], "c", turned),
        ];
        assert_eq!(rig.join_all(Couplings(3)), 2, "train {number}");
        let faces = if turned { End::Rear } else { End::Front };
        Self { rig, ids, faces }
    }

    fn join(&mut self, front: Couplings, rear: Couplings) {
        let [a, b, c] = self.ids;
        self.rig.vehicle_mut(a).state.couplers[End::Rear].couplings = front;
        self.rig.vehicle_mut(b).state.couplers[End::Front].couplings = front;
        self.rig.vehicle_mut(b).state.couplers[End::Rear].couplings = rear;
        self.rig.vehicle_mut(c).state.couplers[self.faces].couplings = rear;
    }
}

fn trace(all: &[Original], number: usize) -> String {
    let mut train = Train::new(all, number);
    let mut dice = Dice {
        state: number as u64,
        health: 1.0,
    };
    let mut text = Text::default();
    let cases = std::env::var("RSZ_TRACE_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok())
        .unwrap_or(CASES);
    for index in 0..cases {
        for id in train.ids {
            set_vehicle(&mut train.rig, id, &mut dice);
        }
        let flags = |dice: &mut Dice| {
            Couplings(if dice.coin() {
                0x7ff
            } else {
                1 | dice.below(2048) as u32
            })
        };
        let front = flags(&mut dice);
        let rear = flags(&mut dice);
        train.join(front, rear);
        for call in 0..6 {
            let who = dice.below(3);
            let id = train.ids[who as usize];
            let dt = dice.pick(&[0.01, 0.02, 0.05, 0.2]);
            let what = dice.below(42);
            let _ = write!(text.0, "#{index}.{call} {what} {who} ");
            let result = train.rig.fleet.with_turn(id, |turn| {
                if what < 16 {
                    control(turn, &mut dice, &mut text, what, dt)
                } else {
                    electric(turn, &mut dice, &mut text, what - 16, dt)
                }
            });
            text.flags(&[result.expect("the vehicle")]);
            for id in train.ids {
                text.0.push('\n');
                let state = &mut train.rig.vehicle_mut(id).state;
                write_controllers(state, &mut text);
                write_circuit(state, &mut text);
                write_electrics(state, &mut text);
            }
            text.0.push('\n');
        }
    }
    text.0
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(1_469_598_103_934_665_603, |hash, letter| {
        (hash ^ u64::from(letter)).wrapping_mul(1_099_511_628_211)
    })
}

#[test]
#[ignore = "needs the C++ sources"]
fn every_step_and_command_leaves_what_the_original_leaves() {
    let Some(all) = definitions() else { return };
    let folder = std::env::var_os("RSZ_TRACE_DIR").map(PathBuf::from);
    if let Some(folder) = &folder {
        let write = |name: String, text: &str| std::fs::write(folder.join(name), text).expect("a file");
        for (number, original) in all.iter().enumerate() {
            write(format!("{number:03}.txt"), &original.text());
        }
        write("count.txt".to_owned(), &all.len().to_string());
        if let Some(only) = std::env::var("RSZ_TRACE_TRAIN")
            .ok()
            .and_then(|number| number.parse().ok())
        {
            write(format!("{only:03}.rust.out"), &trace(&all, only));
            return;
        }
    }
    let threads = 4;
    let mut lines: Vec<(usize, String)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|worker| {
                let all = &all;
                scope.spawn(move || {
                    (worker..all.len())
                        .step_by(threads)
                        .map(|number| {
                            let text = trace(all, number);
                            (
                                number,
                                format!("{number:03} {} {:016x}\n", text.len(), fnv(&text)),
                            )
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a train"))
            .collect()
    });
    lines.sort_unstable();
    let lines: String = lines.into_iter().map(|(_, line)| line).collect();
    if let Some(folder) = &folder {
        std::fs::write(folder.join("trains.rust.out"), &lines).expect("a file");
    }
    assert_eq!(fnv(&lines), 0x571b_5dde_7588_82da, "{:016x}", fnv(&lines));
}
