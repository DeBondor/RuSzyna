// SPDX-License-Identifier: MPL-2.0
//! The fields of a vehicle this part reads and writes: the dice put them into any state, and they are written out with their
//! bits. In the same order as in `differential.cpp`.

use std::fmt::Write as _;

use rsz_core::{End, VehicleId};

use crate::commands::relay::PendingCommand;
use crate::definition::VehicleDefinition;
use crate::electrics::battery::nominal_battery_voltage;
use crate::electrics::state::{GensetFault, PantographValve};
use crate::event::{Event, VehicleSound};
use crate::rig::Rig;
use crate::state::VehicleState;
use crate::types::{Damage, Faults, LampSet, Scope, Side, TractionMode};

/// The same numbers in both languages (splitmix64).
pub(super) struct Dice {
    pub(super) state: u64,
    pub(super) health: f64,
}

impl Dice {
    pub(super) fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub(super) fn below(&mut self, count: i32) -> i32 {
        if count > 0 {
            (self.next() % count as u64) as i32
        } else {
            0
        }
    }

    pub(super) fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(list.len() as i32) as usize]
    }

    pub(super) fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub(super) fn coin(&mut self) -> bool {
        self.below(2) == 1
    }

    pub(super) fn good(&mut self) -> bool {
        self.unit() < self.health
    }

    pub(super) fn bad(&mut self) -> bool {
        !self.good()
    }

    /// A value of a range, its ends often.
    pub(super) fn mixed(&mut self, low: f64, high: f64) -> f64 {
        match self.below(4) {
            0 => low,
            1 => high,
            _ => low + (high - low) * self.unit(),
        }
    }

    pub(super) fn rarely(&mut self, low: f64, high: f64) -> f64 {
        if self.coin() { self.mixed(low, high) } else { 0.0 }
    }

    pub(super) fn scope(&mut self) -> Scope {
        self.pick(&[Scope::Local, Scope::Unit, Scope::Consist])
    }
}

#[derive(Default)]
pub(super) struct Text(pub(super) String);

impl Text {
    pub(super) fn add(&mut self, value: f64) {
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

    pub(super) fn numbers(&mut self, values: &[f64]) {
        values.iter().for_each(|value| self.add(*value));
    }

    pub(super) fn whole(&mut self, values: &[i32]) {
        values.iter().for_each(|value| self.add(f64::from(*value)));
    }

    pub(super) fn flags(&mut self, values: &[bool]) {
        values
            .iter()
            .for_each(|value| self.0.push_str(if *value { "1 " } else { "0 " }));
    }
}

pub(super) fn set_valve(valve: &mut PantographValve, dice: &mut Dice) {
    valve.enabled = dice.coin();
    valve.disabled = dice.coin();
    valve.active = dice.coin();
}

pub(super) fn set_controllers(definition: &VehicleDefinition, state: &mut VehicleState, dice: &mut Dice) {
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
    controllers.second_actual = if dice.coin() {
        controllers.second
    } else {
        dice.below(4)
    };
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

pub(super) fn set_circuit(definition: &VehicleDefinition, state: &mut VehicleState, dice: &mut Dice) {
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

pub(super) fn set_surroundings(state: &mut VehicleState, dice: &mut Dice) {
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

pub(super) fn set_electrics(definition: &VehicleDefinition, state: &mut VehicleState, dice: &mut Dice) {
    let electrics = &mut state.electrics;
    let low = &mut electrics.low_voltage;
    low.battery_on = dice.good();
    low.battery_voltage = nominal_battery_voltage(definition) * dice.mixed(0.6, 1.0);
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

pub(super) fn set_vehicle(rig: &mut Rig, id: VehicleId, dice: &mut Dice) {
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

pub(super) fn write_controllers(state: &VehicleState, text: &mut Text) {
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

pub(super) fn write_circuit(state: &mut VehicleState, text: &mut Text) {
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
    text.numbers(&[
        traction.motor_current,
        traction.total_current,
        traction.line_current,
    ]);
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

pub(super) fn write_electrics(state: &VehicleState, text: &mut Text) {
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
    text.flags(&[compartments.enabled, compartments.disabled, compartments.active]);
    text.numbers(&[f64::from(lights.compartment_intensity)]);
    for end in End::BOTH {
        let lines = &state.couplers[end].power;
        for power in [&lines.high, &lines.v110, &lines.v24] {
            text.numbers(&[power.current, power.voltage]);
            text.flags(&[power.local, power.live]);
        }
    }
}
