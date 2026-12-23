// SPDX-License-Identifier: MPL-2.0
//! Whole vehicles under power against the original: `tests/reference/run.sh` runs the scenarios `traction_*` through
//! tools/cpp-reference first and tells where the results are.

mod support;

use std::path::Path;

use rsz_brakes::distributors::InitialState;
use rsz_core::End;
use rsz_dynamics::adhesion::Wheelset;
use rsz_dynamics::induction_motor::InductionMotor;
use rsz_physics::Vehicle;
use rsz_physics::traction::circuits::CircuitState;
use rsz_physics::traction::circuits::grouped::GroupedState;
use rsz_vehicle_def::fiz::TrainKind;
use support::folder;
use support::replay::{Column, Outcome, replay};

fn flag(on: bool) -> f64 {
    f64::from(u8::from(on))
}

/// A number of single precision as the original writes it: the shortest text which gives it back.
fn single(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::NAN)
}

/// A value of a wheelset, 0 without one.
fn wheelset(vehicle: &Vehicle, wheelset: usize, value: fn(&Wheelset) -> f64) -> f64 {
    let wheelsets = vehicle.state.body.wheels.wheelsets.wheelsets();
    wheelsets.get(wheelset).map_or(0.0, value)
}

/// A value of the induction motors, 0 for a vehicle without them.
fn motor(vehicle: &Vehicle, value: fn(&InductionMotor) -> f64) -> f64 {
    vehicle.state.traction.induction.as_ref().map_or(0.0, value)
}

/// A value of the groups of motors of a circuit with its own parts.
fn groups(vehicle: &Vehicle, value: fn(&GroupedState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Compound(circuit)) => value(&circuit.shared),
        Some(CircuitState::Alternator(circuit)) => value(&circuit.shared),
        Some(CircuitState::Exciter(circuit)) => value(&circuit.shared),
        _ => 0.0,
    }
}

/// What the motors, their relays and the controllers keep, and how the vehicle moves by it.
pub const COLUMNS: &[Column] = &[
    ("Vel", |v| v.state.body.speed),
    ("travelSpeed", |v| v.state.body.velocity),
    ("FStand", |v| v.state.body.forces.resisting),
    ("brakingForce", |v| v.state.body.forces.braking),
    ("brakes.handBrakePosition", |v| f64::from(v.state.air.brakes.levers.hand_brake)),
    ("wheelsetAdhesion.slip.0", |v| wheelset(v, 0, |w| w.slip)),
    ("wheelsetAdhesion.slip.1", |v| wheelset(v, 1, |w| w.slip)),
    ("wheelsetAdhesion.loads.0", |v| wheelset(v, 0, |w| w.load)),
    ("wheelsetAdhesion.forces.0", |v| wheelset(v, 0, |w| w.force)),
    ("wheelsetAdhesion.slip.3", |v| wheelset(v, 3, |w| w.slip)),
    ("FTotal", |v| v.state.body.forces.total),
    ("accS", |v| v.state.body.acceleration),
    ("FTrain", |v| v.state.body.forces.driving),
    ("nrotValue", |v| v.state.body.wheels.revolutions),
    ("slippingWheels", |v| flag(v.state.body.wheels.slipping)),
    ("ft", |v| v.state.traction.force),
    ("Fw", |v| v.state.traction.wheel_force),
    ("Mw", |v| v.state.traction.wheel_moment),
    ("motorMoment", |v| v.state.traction.motor_moment),
    ("enrot", |v| v.state.traction.revolutions),
    ("Im", |v| v.state.traction.motor_current),
    ("Itot", |v| v.state.traction.total_current),
    ("TotalCurrent", |v| v.state.traction.line_current),
    ("EngineVoltage", |v| v.state.traction.engine_voltage),
    ("EnginePower", |v| v.state.traction.engine_power),
    ("RventRot", |v| v.state.traction.resistor_fan_revolutions),
    ("ResistorsFlag", |v| flag(v.state.traction.resistors_on)),
    ("FuseFlag", |v| flag(v.state.traction.fuse_blown)),
    ("Imax", |v| f64::from(v.state.traction.max_current)),
    ("mainCtrlPos", |v| f64::from(v.state.controllers.main)),
    ("MainCtrlActualPos", |v| {
        f64::from(v.state.controllers.main_actual)
    }),
    ("scndCtrlPos", |v| f64::from(v.state.controllers.second)),
    ("ScndCtrlActualPos", |v| {
        f64::from(v.state.controllers.second_actual)
    }),
    ("DirActive", |v| f64::from(v.state.controllers.direction)),
    ("DirAbsolute", |v| f64::from(v.state.controllers.direction_absolute)),
    ("autoRelayFlag", |v| flag(v.state.controllers.auto_relay)),
    ("eimic", |v| v.state.controllers.integrated.demand),
    ("eimicReal", |v| v.state.controllers.integrated.effective),
    ("eim_localbrake", |v| v.state.controllers.integrated.local_brake),
    ("anPos", |v| v.state.controllers.analog),
    ("lineBreaker.closed", |v| flag(v.state.traction.main.line_breaker.closed)),
    ("lineBreaker.initCountdown", |v| {
        v.state.traction.main.line_breaker.init_countdown
    }),
    ("lineContactors.closed", |v| flag(v.state.traction.main.contactors.closed)),
    ("lineContactors.lastSwitchTime", |v| {
        v.state.traction.main.contactors.since_switch
    }),
    ("protection.noVoltage", |v| {
        flag(v.state.traction.main.relays.undervoltage_holds)
    }),
    ("protection.overvoltage", |v| {
        flag(v.state.traction.main.relays.overvoltage_holds)
    }),
    ("protection.ground", |v| flag(v.state.traction.main.relays.ground_holds)),
    ("protection.pressureSwitch", |v| {
        flag(v.state.traction.main.relays.pressure_switch)
    }),
    ("converter.running", |v| flag(v.state.electrics.converter.running)),
    ("wheelsetForceShared", |v| flag(v.state.traction.force_shares.given)),
    ("wheelsetForceShares.0", |v| v.state.traction.force_shares.shares[0]),
    ("wheelsetForceShares.3", |v| v.state.traction.force_shares.shares[3]),
    ("MotorBlowers.0.is_active", |v| {
        flag(v.state.traction.blowers[End::Front].active)
    }),
    ("MotorBlowers.0.revolutions", |v| {
        single(v.state.traction.blowers[End::Front].revolutions)
    }),
    ("MotorBlowers.1.revolutions", |v| {
        single(v.state.traction.blowers[End::Rear].revolutions)
    }),
    ("MotorBlowers.1.stop_timer", |v| {
        single(v.state.traction.blowers[End::Rear].stop_timer)
    }),
    ("brakes.electrodynamic.on", |v| {
        flag(v.state.air.brakes.electrodynamic.on)
    }),
    ("brakes.electrodynamic.controllerPosition", |v| {
        v.state.air.brakes.electrodynamic.controller
    }),
    ("brakes.electrodynamic.emuWorking", |v| {
        flag(v.state.air.brakes.electrodynamic.unit_works)
    }),
    ("brakes.electrodynamic.resistorFansRunning", |v| {
        flag(v.state.air.brakes.electrodynamic.resistor_fans)
    }),
    ("brakes.electrodynamic.resistorFansTimer", |v| {
        v.state.air.brakes.electrodynamic.resistor_fans_timer
    }),
    ("brakes.cylinderPressure", |v| v.state.air.brakes.cylinder_pressure),
    ("brakes.independentCylinderPressure", |v| {
        v.state.air.brakes.independent_cylinder_pressure
    }),
    ("brakes.independentValveFlow", |v| v.state.air.brakes.independent_flow),
    ("brakes.unitForce", |v| v.state.air.brakes.unit_force),
    ("EpForce", |v| v.state.air.brakes.ep_force),
    ("RunningTraction.TractionVoltage", |v| {
        v.state.body.catenary.voltage
    }),
    ("EnergyMeter.first", |v| v.state.electrics.energy.drawn),
    ("EnergyMeter.second", |v| v.state.electrics.energy.returned),
    ("inductionMotor.state.force", |v| motor(v, |m| m.state.force)),
    ("inductionMotor.state.linkVoltage", |v| motor(v, |m| m.state.link_voltage)),
    ("inductionMotor.state.supplyFrequency", |v| {
        motor(v, |m| m.state.supply_frequency)
    }),
    ("inductionMotor.state.powerLimit", |v| {
        motor(v, |m| m.state.power_limit)
    }),
    ("inductionMotor.state.lineCurrent", |v| motor(v, |m| m.state.line_current)),
    ("shuntRelay.blocked", |v| {
        flag(v.state.traction.shunt_current_relay.blocked)
    }),
    ("shuntRelay.timer", |v| v.state.traction.shunt_current_relay.timer),
    ("shuntResistanceRelay.timer", |v| v.state.traction.shunt_resistance_timer),
    ("diesel.fill", |v| v.state.diesel.engine.fill),
    ("diesel.power", |v| v.state.diesel.engine.power),
    ("diesel.torque", |v| v.state.diesel.engine.torque),
    ("dieselGenerator.field", |v| v.state.diesel.generator.field),
    ("dieselGenerator.loadRegulator", |v| {
        v.state.diesel.generator.load_regulator
    }),
    ("dieselGovernor.rack", |v| v.state.diesel.governor.rack),
    ("dieselGovernor.shaftPower", |v| v.state.diesel.governor.shaft_power),
    ("dieselMainCircuit.circuit.excited", |v| groups(v, |g| flag(g.excited))),
    ("dieselMainCircuit.circuit.shaftPower", |v| {
        groups(v, |g| g.shaft_power)
    }),
    ("dieselMainCircuit.circuit.last.voltage", |v| {
        groups(v, |g| g.last.voltage)
    }),
    ("dieselMainCircuit.circuit.groups.currents.0", |v| {
        groups(v, |g| g.groups.currents[0])
    }),
    ("dieselMainCircuit.circuit.groups.currents.1", |v| {
        groups(v, |g| g.groups.currents[1])
    }),
    ("dieselMainCircuit.circuit.groups.temperatures.0", |v| {
        groups(v, |g| g.groups.temperatures[0])
    }),
    ("dieselMainCircuit.circuit.groups.fieldTemperatures.1", |v| {
        groups(v, |g| g.groups.field_temperatures[1])
    }),
    ("dieselMainCircuit.circuit.groups.bridgeCurrent", |v| {
        groups(v, |g| g.groups.bridge_current)
    }),
    ("dieselMainCircuit.circuit.groups.slipping", |v| {
        groups(v, |g| flag(g.groups.slipping))
    }),
    ("dieselMainCircuit.circuit.groups.tripped.0", |v| {
        groups(v, |g| flag(g.groups.tripped[0]))
    }),
    ("dieselMainCircuit.circuit.blowersMissing", |v| {
        groups(v, |g| flag(g.blowers_missing))
    }),
];

/// Gives a vehicle the delays and the pressures of the brake the dice of the original gave it, and the air and the place of the
/// driver's valve which come of them.
pub fn as_drawn(vehicle: &mut Vehicle, value: &dyn Fn(&str) -> Option<f64>) {
    let of = |name: &str| value(name).unwrap_or_else(|| panic!("no {name}"));
    let mut distributor = vehicle.definition().brakes.make_distributor();
    let given = vehicle.definition().fiz.brakes.delays;
    let state = &mut vehicle.state;
    let individual = &mut state.individual;
    for (at, factor) in individual.brake_delay_factors.iter_mut().enumerate().skip(1) {
        if given[at] != 0.0 {
            *factor = of(&format!("brakes.config.delays.{at}")) / given[at];
        }
    }
    individual.pipe_high_pressure = of("brakes.config.pipeHighPressure");
    individual.pipe_low_pressure = of("brakes.config.pipeLowPressure");
    let brakes = &mut state.air.brakes;
    // every vehicle of these scenarios is put down ready
    distributor.init(&InitialState {
        pipe: individual.pipe_high_pressure,
        pipe_high: individual.pipe_high_pressure,
        pipe_low: individual.pipe_low_pressure,
        cylinder: brakes.cylinder_pressure,
        delay: brakes.delay_setting,
    });
    *brakes.distributor = distributor;
    brakes.handle.init(individual.pipe_high_pressure);
    brakes.control_reservoir_pressure = of("brakes.controlReservoirPressure");
    brakes.pipe_limiter_pressure = of("brakes.pipeLimiterPressure");
    brakes.equivalent_pipe_pressure = of("brakes.equivalentPipePressure");
    brakes.levers.handle = of("brakes.handlePosition") as i32;
    brakes.levers.handle_real = of("brakes.handlePositionReal");
    brakes.levers.handle_smooth = brakes.levers.handle_real;
    let pipe = &mut state.air.brake_pipe;
    pipe.pressure = of("brakePipe.pressure");
    pipe.reservoir.fill(pipe.pressure);
}

/// The same, and the valve of the independent brake which the original gives a diesel unit: only that of an electric one is
/// faster there, and the air part makes it fast for both (see "Missing" in the README.md).
fn with_the_valve_of_the_original(vehicle: &mut Vehicle, value: &dyn Fn(&str) -> Option<f64>) {
    as_drawn(vehicle, value);
    let definition = vehicle.definition();
    let electric = definition.train_kind() == TrainKind::Emu;
    let highest = definition.fiz.brakes.max_cylinder_pressure.local;
    let valve = definition.brakes.make_independent_handle(highest, electric);
    *vehicle.state.air.brakes.independent_handle = valve;
}

/// Does a scenario again and compares what the run wrote.
fn against_the_original(scenario: &str) -> Option<Outcome> {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return None;
    };
    let scenarios = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let rows = results.join(format!("{scenario}.csv"));
    let rows = std::fs::read_to_string(&rows).unwrap_or_else(|error| panic!("{}: {error}", rows.display()));
    let written: Vec<&str> = rows.lines().next().unwrap_or_default().split(',').collect();
    // a run has the columns of a part only if a vehicle of it has the part
    let columns: Vec<Column> = COLUMNS
        .iter()
        .filter(|(name, _)| written.contains(name))
        .copied()
        .collect();
    let outcome = replay(scenario, &scenarios, &results, &installation, &columns, with_the_valve_of_the_original);
    outcome.print(scenario);
    Some(outcome)
}

fn as_the_original(scenario: &str, share: f64) {
    if let Some(outcome) = against_the_original(scenario) {
        outcome.assert_within(share);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn series_motors_go_up_the_resistors_and_the_shunting() {
    as_the_original("traction_series", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_relays_trip_and_are_set_again() {
    as_the_original("traction_relays", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn series_motors_brake() {
    as_the_original("traction_electrodynamic", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn units_start_by_themselves() {
    as_the_original("traction_units", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn induction_motors_drive_and_brake() {
    as_the_original("traction_inverters", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn generators_with_every_relay_of_the_shunting() {
    as_the_original("traction_generators", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_main_circuits_of_sm41_sp32_and_st43() {
    as_the_original("traction_circuits", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_sm31_on_part_of_its_motors_and_with_the_emergency_excitation() {
    as_the_original("traction_emergency", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn diesels_drive_by_a_shaft() {
    as_the_original("traction_shafts", 1e-9);
}
