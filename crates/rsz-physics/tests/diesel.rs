// SPDX-License-Identifier: MPL-2.0
//! The engines, the transmissions and the heat of whole vehicles against the original: `tests/reference/run.sh` runs the
//! scenarios `diesel_*` through tools/cpp-reference first and tells where the results are.

mod support;

use std::path::Path;

use rsz_brakes::distributors::InitialState;
use rsz_dynamics::diesel_cooling::DieselCooling;
use rsz_physics::Vehicle;
use rsz_physics::traction::circuits::CircuitState;
use rsz_physics::traction::circuits::selective::SelectiveState;
use support::folder;
use support::replay::{Column, replay};

fn flag(on: bool) -> f64 {
    f64::from(u8::from(on))
}

/// A value of the balance of heat, or the one a vehicle without it has in the original.
fn cooling(vehicle: &Vehicle, without: f64, value: fn(&DieselCooling) -> f64) -> f64 {
    vehicle.state.diesel.cooling.as_ref().map_or(without, value)
}

/// A value of the circuit of the ST44, 0 for the others.
fn selective(vehicle: &Vehicle, value: fn(&SelectiveState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Selective(circuit)) => value(circuit),
        _ => 0.0,
    }
}

/// What the engine, its pumps and its transmission keep.
const DIESEL: &[Column] = &[
    ("diesel.fill", |v| v.state.diesel.engine.fill),
    ("diesel.clutchState", |v| v.state.diesel.engine.clutch),
    ("diesel.clutchPressure", |v| v.state.diesel.engine.clutch_pressure),
    ("diesel.automaticGearShift", |v| v.state.diesel.engine.gear_shift),
    ("diesel.startupRequested", |v| {
        flag(v.state.diesel.engine.startup_requested)
    }),
    ("diesel.ignitionRequested", |v| {
        flag(v.state.diesel.engine.ignition_requested)
    }),
    ("diesel.spinningUp", |v| flag(v.state.diesel.engine.spinning_up)),
    ("diesel.firingCountdown", |v| {
        v.state.diesel.engine.firing_countdown
    }),
    ("diesel.clutchSlip", |v| v.state.diesel.engine.clutch_slip),
    ("diesel.previousRevolutions", |v| {
        v.state.diesel.engine.previous_revolutions
    }),
    ("diesel.torque", |v| v.state.diesel.engine.torque),
    ("diesel.power", |v| v.state.diesel.engine.power),
    ("diesel.governorMinRevolutions", |v| {
        v.state.diesel.engine.governor_min
    }),
    ("diesel.governorMaxRevolutions", |v| {
        v.state.diesel.engine.governor_max
    }),
    ("diesel.fuelConsumptionActual", |v| {
        v.state.diesel.engine.fuel_flow
    }),
    ("diesel.fuelConsumedTotal", |v| v.state.diesel.engine.fuel_used),
    ("diesel.heat.cooling", |v| flag(v.state.diesel.heat.cooling)),
    ("diesel.heat.PA", |v| flag(v.state.diesel.heat.fault)),
    ("diesel.heat.rpmw", |v| f64::from(v.state.diesel.heat.fan)),
    ("diesel.heat.rpmwz", |v| f64::from(v.state.diesel.heat.fan_target)),
    ("diesel.heat.zaluzje1", |v| flag(v.state.diesel.heat.shutters)),
    ("diesel.heat.rpmw2", |v| {
        f64::from(v.state.diesel.heat.auxiliary_fan)
    }),
    ("diesel.heat.rpmwz2", |v| {
        f64::from(v.state.diesel.heat.auxiliary_fan_target)
    }),
    ("diesel.heat.zaluzje2", |v| {
        flag(v.state.diesel.heat.auxiliary_shutters)
    }),
    ("diesel.heat.Te", |v| f64::from(v.state.diesel.heat.ambient)),
    ("diesel.heat.Ts", |v| {
        f64::from(v.state.diesel.heat.engine_temperature)
    }),
    ("diesel.heat.To", |v| {
        f64::from(v.state.diesel.heat.oil_temperature)
    }),
    ("diesel.heat.Tsr", |v| {
        f64::from(v.state.diesel.heat.radiator_temperature)
    }),
    ("diesel.heat.Twy", |v| {
        f64::from(v.state.diesel.heat.water_temperature)
    }),
    ("diesel.heat.Tsr2", |v| {
        f64::from(v.state.diesel.heat.auxiliary_radiator_temperature)
    }),
    ("diesel.heat.Twy2", |v| {
        f64::from(v.state.diesel.heat.auxiliary_water_temperature)
    }),
    ("diesel.heat.temperatura1", |v| {
        f64::from(v.state.diesel.heat.gauge)
    }),
    ("diesel.heat.temperatura2", |v| {
        f64::from(v.state.diesel.heat.auxiliary_gauge)
    }),
    ("diesel.heat.engine_is_hot", |v| {
        flag(v.state.diesel.heat.engine_is_hot)
    }),
    ("coolingSwitches.automatic", |v| {
        flag(v.state.diesel.cooling_switches.automatic)
    }),
    ("torqueConverter.fill", |v| v.state.diesel.converter.fill),
    ("torqueConverter.lockedUp", |v| {
        flag(v.state.diesel.converter.locked_up)
    }),
    ("torqueConverter.torqueIn", |v| v.state.diesel.converter.torque_in),
    ("torqueConverter.torqueOut", |v| {
        v.state.diesel.converter.torque_out
    }),
    ("torqueConverter.torqueRatio", |v| {
        v.state.diesel.converter.torque_ratio
    }),
    ("torqueConverter.revolutionsIn", |v| {
        v.state.diesel.converter.revolutions_in
    }),
    ("torqueConverter.revolutionsOut", |v| {
        v.state.diesel.converter.revolutions_out
    }),
    ("retarder.fill", |v| v.state.diesel.retarder.fill),
    ("retarder.torque", |v| v.state.diesel.retarder.torque),
    ("retarder.revolutions", |v| v.state.diesel.retarder.revolutions),
    ("retarder.clutchActive", |v| flag(v.state.diesel.retarder.clutch)),
    ("dieselGenerator.excitation", |v| {
        v.state.diesel.generator.excitation
    }),
    ("dieselGenerator.field", |v| v.state.diesel.generator.field),
    ("dieselGenerator.loadRegulator", |v| {
        v.state.diesel.generator.load_regulator
    }),
    ("dieselGenerator.filteredPower", |v| {
        v.state.diesel.generator.filtered_power
    }),
    ("dieselGenerator.lastPosition", |v| {
        f64::from(v.state.diesel.generator.position)
    }),
    ("dieselGenerator.lastCurrent", |v| {
        v.state.diesel.generator.current
    }),
    ("dieselGovernor.maxRpm", |v| v.state.diesel.governor.max_rpm),
    ("dieselGovernor.maxGeneratorPower", |v| {
        v.state.diesel.governor.max_generator_power
    }),
    ("dieselGovernor.engaged", |v| {
        flag(v.state.diesel.governor.engaged)
    }),
    ("dieselGovernor.integral", |v| v.state.diesel.governor.integral),
    ("dieselGovernor.rack", |v| v.state.diesel.governor.rack),
    ("dieselGovernor.setRevolutions", |v| {
        v.state.diesel.governor.set_revolutions
    }),
    ("dieselGovernor.boost", |v| v.state.diesel.governor.boost),
    ("dieselGovernor.shaftPower", |v| {
        v.state.diesel.governor.shaft_power
    }),
    ("dieselGovernor.primed", |v| flag(v.state.diesel.governor.primed)),
    ("DEDynamicBrake.level", |v| v.state.diesel.dynamic_brake.level),
    ("DEDynamicBrake.force", |v| v.state.diesel.dynamic_brake.force),
    ("engineOverspeed", |v| flag(v.state.diesel.guard.overspeed)),
    ("starterCurrent", |v| v.state.diesel.guard.starter_current),
    ("crankingTime", |v| v.state.diesel.guard.cranking_time),
    ("FuelPump.is_enabled", |v| flag(v.state.diesel.fuel_pump.enabled)),
    ("FuelPump.is_disabled", |v| {
        flag(v.state.diesel.fuel_pump.disabled)
    }),
    ("FuelPump.is_active", |v| flag(v.state.diesel.fuel_pump.active)),
    ("OilPump.is_enabled", |v| flag(v.state.diesel.oil_pump.enabled)),
    ("OilPump.is_active", |v| flag(v.state.diesel.oil_pump.active)),
    ("OilPump.resource_amount", |v| {
        f64::from(v.state.diesel.oil_pump.amount)
    }),
    ("OilPump.pressure_target", |v| {
        f64::from(v.state.diesel.oil_pump.pressure_target)
    }),
    ("OilPump.pressure", |v| {
        f64::from(v.state.diesel.oil_pump.pressure)
    }),
    ("WaterPump.is_enabled", |v| {
        flag(v.state.diesel.water_pump.enabled)
    }),
    ("WaterPump.is_active", |v| flag(v.state.diesel.water_pump.active)),
    ("WaterPump.breaker", |v| flag(v.state.diesel.water_pump_breaker)),
    ("WaterHeater.breaker", |v| {
        flag(v.state.diesel.water_heater.breaker)
    }),
    ("WaterHeater.is_enabled", |v| {
        flag(v.state.diesel.water_heater.enabled)
    }),
    ("WaterHeater.is_active", |v| {
        flag(v.state.diesel.water_heater.active)
    }),
    ("WaterHeater.is_damaged", |v| {
        flag(v.state.diesel.water_heater.damaged)
    }),
    ("waterCircuitsLink", |v| flag(v.state.diesel.water_circuits_link)),
    ("diesel.heat.water.is_cold", |v| {
        flag(v.state.diesel.heat.water.cold)
    }),
    ("diesel.heat.water.is_warm", |v| {
        flag(v.state.diesel.heat.water.warm)
    }),
    ("diesel.heat.water.is_hot", |v| {
        flag(v.state.diesel.heat.water.hot)
    }),
    ("diesel.heat.water.is_flowing", |v| {
        flag(v.state.diesel.heat.water.flowing)
    }),
    ("diesel.heat.water_aux.is_cold", |v| {
        flag(v.state.diesel.heat.auxiliary_water.cold)
    }),
    ("diesel.heat.water_aux.is_warm", |v| {
        flag(v.state.diesel.heat.auxiliary_water.warm)
    }),
    ("diesel.heat.water_aux.is_hot", |v| {
        flag(v.state.diesel.heat.auxiliary_water.hot)
    }),
    ("diesel.heat.water_aux.is_flowing", |v| {
        flag(v.state.diesel.heat.auxiliary_water.flowing)
    }),
    ("diesel.heat.oil.is_cold", |v| flag(v.state.diesel.heat.oil.cold)),
    ("diesel.heat.oil.is_warm", |v| flag(v.state.diesel.heat.oil.warm)),
    ("diesel.heat.oil.is_hot", |v| flag(v.state.diesel.heat.oil.hot)),
    ("diesel.heat.oil.is_flowing", |v| {
        flag(v.state.diesel.heat.oil.flowing)
    }),
];

/// What the engine drives, and how the vehicle moves by it.
const VEHICLE: &[Column] = &[
    ("FStand", |v| v.state.body.forces.resisting),
    ("FTotal", |v| v.state.body.forces.total),
    ("brakingForce", |v| v.state.body.forces.braking),
    ("accS", |v| v.state.body.acceleration),
    ("Vel", |v| v.state.body.speed),
    ("travelSpeed", |v| v.state.body.velocity),
    ("nrotValue", |v| v.state.body.wheels.revolutions),
    ("slippingWheels", |v| flag(v.state.body.wheels.slipping)),
    ("ft", |v| v.state.traction.force),
    ("Fw", |v| v.state.traction.wheel_force),
    ("Mw", |v| v.state.traction.wheel_moment),
    ("motorMoment", |v| v.state.traction.motor_moment),
    ("enrot", |v| v.state.traction.revolutions),
    ("Im", |v| v.state.traction.motor_current),
    ("Itot", |v| v.state.traction.total_current),
    ("EngineVoltage", |v| v.state.traction.engine_voltage),
    ("EnginePower", |v| v.state.traction.engine_power),
    ("RventRot", |v| v.state.traction.resistor_fan_revolutions),
    ("ScndCtrlActualPos", |v| {
        f64::from(v.state.controllers.second_actual)
    }),
    ("scndCtrlPos", |v| f64::from(v.state.controllers.second)),
    ("lineBreaker.closed", |v| {
        flag(v.state.traction.main.line_breaker.closed)
    }),
    ("lineContactors.closed", |v| {
        flag(v.state.traction.main.contactors.closed)
    }),
    ("brakes.cylinderPressure", |v| {
        v.state.air.brakes.cylinder_pressure
    }),
    ("dieselCooling.engineWater", |v| cooling(v, 20.0, |c| c.engine_water)),
    ("dieselCooling.oil", |v| cooling(v, 20.0, |c| c.oil)),
    ("dieselCooling.oilWater", |v| cooling(v, 20.0, |c| c.oil_water)),
    ("dieselCooling.fanRpm", |v| cooling(v, 0.0, |c| c.fan_rpm)),
    ("dieselCooling.engineShutters", |v| {
        cooling(v, 0.0, |c| flag(c.engine_shutters))
    }),
    ("dieselCooling.oilShutters", |v| {
        cooling(v, 0.0, |c| flag(c.oil_shutters))
    }),
    ("dieselMainCircuit.excitation.output", |v| {
        selective(v, |c| c.excitation.output)
    }),
    ("dieselMainCircuit.excitation.fieldCurrent", |v| {
        selective(v, |c| c.excitation.field_current)
    }),
    ("dieselMainCircuit.excitation.exciterVoltage", |v| {
        selective(v, |c| c.excitation.exciter_voltage)
    }),
    ("dieselMainCircuit.excitation.emf", |v| {
        selective(v, |c| c.excitation.emf)
    }),
    ("dieselMainCircuit.motors.generatorTemperature", |v| {
        selective(v, |c| c.motors.generator_temperature)
    }),
    ("dieselMainCircuit.motors.voltage", |v| {
        selective(v, |c| c.motors.voltage)
    }),
    ("dieselMainCircuit.motors.current", |v| {
        selective(v, |c| c.motors.current)
    }),
    ("dieselMainCircuit.motors.temperatures.0", |v| {
        selective(v, |c| c.motors.temperatures.first().copied().unwrap_or_default())
    }),
];

/// Gives a vehicle the delays and the pressures of the brake the dice of the original gave it, and the air and the place of the
/// driver's valve which come of them.
fn as_drawn(vehicle: &mut Vehicle, value: &dyn Fn(&str) -> Option<f64>) {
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
    let drawn = of("brakePipe.pressure");
    distributor.init(&InitialState {
        pipe: drawn,
        pipe_high: individual.pipe_high_pressure,
        pipe_low: individual.pipe_low_pressure,
        cylinder: brakes.cylinder_pressure,
        delay: brakes.delay_setting,
    });
    *brakes.distributor = distributor;
    brakes.handle.init(drawn);
    brakes.control_reservoir_pressure = of("brakes.controlReservoirPressure");
    brakes.pipe_limiter_pressure = of("brakes.pipeLimiterPressure");
    brakes.equivalent_pipe_pressure = of("brakes.equivalentPipePressure");
    brakes.levers.handle = of("brakes.handlePosition") as i32;
    brakes.levers.handle_real = of("brakes.handlePositionReal");
    brakes.levers.handle_smooth = brakes.levers.handle_real;
    let pipe = &mut state.air.brake_pipe;
    pipe.pressure = drawn;
    pipe.reservoir.fill(pipe.pressure);
}

/// Does a scenario again and compares what the run wrote; no column may be further apart than a share of its largest value.
fn as_the_original(scenario: &str, share: f64) {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return;
    };
    let scenarios = std::env::var("SCNDIR").map_or_else(
        |_| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference"),
        std::path::PathBuf::from,
    );
    let rows = results.join(format!("{scenario}.csv"));
    let rows = std::fs::read_to_string(&rows).unwrap_or_else(|error| panic!("{}: {error}", rows.display()));
    let written: Vec<&str> = rows.lines().next().unwrap_or_default().split(',').collect();
    // a run has the columns of a part only if a vehicle of it has the part
    let columns: Vec<Column> = VEHICLE
        .iter()
        .chain(DIESEL)
        .filter(|(name, _)| written.contains(name))
        .copied()
        .collect();
    let outcome = replay(scenario, &scenarios, &results, &installation, &columns, as_drawn);
    outcome.print(scenario);
    outcome.assert_within(share);
}

#[test]
#[ignore = "scratch"]
fn scratch() {
    let name = std::env::var("SCN").unwrap();
    let results = folder("RSZ_REF_PHYSICS").unwrap();
    let rows = std::fs::read_to_string(results.join(format!("{name}.csv"))).unwrap();
    let written: Vec<&str> = rows.lines().next().unwrap_or_default().split(',').collect();
    let mut columns: Vec<Column> = VEHICLE
        .iter()
        .chain(DIESEL)
        .filter(|(name, _)| written.contains(name))
        .copied()
        .collect();
    columns[0].1 = |v| {
        LOG.with_borrow_mut(|log| {
            use std::fmt::Write;
            for (_, value) in VEHICLE.iter().chain(DIESEL) {
                let _ = write!(log, "{},", value(v));
            }
            log.push('\n');
        });
        v.state.body.speed
    };
    let scenarios = std::path::PathBuf::from(std::env::var("SCNDIR").unwrap());
    let outcome = replay(&name, &scenarios, &results, &folder("RSZ_MASZYNA_DIR").unwrap(), &columns, as_drawn);
    for other in &outcome.operations.1 {
        println!("{other}");
    }
    let mut text: String = VEHICLE.iter().chain(DIESEL).map(|(name, _)| format!("{name},")).collect();
    text.push('\n');
    LOG.with_borrow(|log| text.push_str(log));
    std::fs::write(results.join(format!("{name}.ours")), text).unwrap();
}
thread_local! { static LOG: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
