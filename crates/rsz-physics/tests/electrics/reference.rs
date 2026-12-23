// SPDX-License-Identifier: MPL-2.0
//! The controllers and the electrics against the original: `tests/reference/run.sh` runs the scenarios `electrics_*` through
//! tools/cpp-reference first and tells where the results are.

use std::path::Path;

use rsz_brakes::distributors::InitialState;
use rsz_core::End;
use rsz_physics::Vehicle;
use rsz_physics::electrics::state::PowerCircuit;

use crate::support::folder;
use crate::support::replay::{Column, replay};

fn flag(on: bool) -> f64 {
    f64::from(u8::from(on))
}

/// A number of single precision as the original writes it: the shortest text which gives it back.
fn single(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::NAN)
}

fn circuit(vehicle: &Vehicle, of: fn(&Vehicle) -> &PowerCircuit) -> (f64, f64) {
    let PowerCircuit { voltage, current } = of(vehicle);
    (*voltage, *current)
}

/// The columns of both ends of a vehicle.
macro_rules! ends {
    ($($name:literal $rest:literal => |$vehicle:ident, $end:ident| $value:expr;)*) => {
        [$(
            (concat!($name, "0", $rest), {
                fn front($vehicle: &Vehicle) -> f64 {
                    let $end = End::Front;
                    $value
                }
                front
            }),
            (concat!($name, "1", $rest), {
                fn rear($vehicle: &Vehicle) -> f64 {
                    let $end = End::Rear;
                    $value
                }
                rear
            }),
        )*]
    };
}

/// What the controllers and the speed control keep.
const CONTROLLERS: &[Column] = &[
    ("mainCtrlPos", |v| f64::from(v.state.controllers.main)),
    ("MainCtrlActualPos", |v| {
        f64::from(v.state.controllers.main_actual)
    }),
    ("scndCtrlPos", |v| f64::from(v.state.controllers.second)),
    ("ScndCtrlActualPos", |v| {
        f64::from(v.state.controllers.second_actual)
    }),
    ("DirActive", |v| f64::from(v.state.controllers.direction)),
    ("DirAbsolute", |v| {
        f64::from(v.state.controllers.direction_absolute)
    }),
    ("delayCtrlFlag", |v| flag(v.state.controllers.waits_on_first)),
    ("autoRelayFlag", |v| flag(v.state.controllers.auto_relay)),
    ("anPos", |v| v.state.controllers.analog),
    ("eimic", |v| v.state.controllers.integrated.demand),
    ("eimicReal", |v| v.state.controllers.integrated.effective),
    ("eimicAnalog", |v| v.state.controllers.integrated.analog),
    ("eimic_step_progress", |v| {
        v.state.controllers.integrated.step_progress
    }),
    ("eim_localbrake", |v| v.state.controllers.integrated.local_brake),
    ("eimicSpeedCtrlValue", |v| v.state.controllers.speed_control.limit),
    ("eimicSpeedCtrlIntegral", |v| {
        v.state.controllers.speed_control.integral
    }),
    ("SpeedCtrlValue", |v| v.state.controllers.speed_control.speed),
    ("SpeedCtrlTimer", |v| v.state.controllers.speed_control.timer),
    ("newSpeed", |v| v.state.controllers.speed_control.new_speed),
    ("SpeedCtrlUnit.IsActive", |v| {
        flag(v.state.controllers.speed_control.active)
    }),
    ("SpeedCtrlUnit.Start", |v| {
        flag(v.state.controllers.speed_control.starting)
    }),
    ("SpeedCtrlUnit.ManualStateOverride", |v| {
        flag(v.state.controllers.speed_control.manual_override)
    }),
    ("SpeedCtrlUnit.BrakeInterventionBraking", |v| {
        flag(v.state.controllers.speed_control.intervention_braking)
    }),
    ("SpeedCtrlUnit.BrakeInterventionUnbraking", |v| {
        flag(v.state.controllers.speed_control.intervention_releasing)
    }),
    ("SpeedCtrlUnit.Standby", |v| {
        flag(v.state.controllers.speed_control.standby)
    }),
    ("SpeedCtrlUnit.Parking", |v| {
        flag(v.state.controllers.speed_control.parking)
    }),
    ("SpeedCtrlUnit.DesiredVelocity", |v| {
        v.state.controllers.speed_control.desired_speed
    }),
    ("SpeedCtrlUnit.DesiredPower", |v| {
        v.state.controllers.speed_control.desired_power
    }),
    ("motorDisconnector.on", |v| {
        flag(v.state.controllers.disconnector.on)
    }),
];

/// The main circuit, and what the traction makes of it.
const MAIN_CIRCUIT: &[Column] = &[
    ("lineBreaker.closed", |v| {
        flag(v.state.traction.main.line_breaker.closed)
    }),
    ("lineBreaker.initCountdown", |v| {
        v.state.traction.main.line_breaker.init_countdown
    }),
    ("lineContactors.closed", |v| {
        flag(v.state.traction.main.contactors.closed)
    }),
    ("lineContactors.lastSwitchTime", |v| {
        v.state.traction.main.contactors.since_switch
    }),
    ("protection.noVoltage", |v| {
        flag(v.state.traction.main.relays.undervoltage_holds)
    }),
    ("protection.overvoltage", |v| {
        flag(v.state.traction.main.relays.overvoltage_holds)
    }),
    ("protection.ground", |v| {
        flag(v.state.traction.main.relays.ground_holds)
    }),
    ("protection.pressureSwitch", |v| {
        flag(v.state.traction.main.relays.pressure_switch)
    }),
    ("Itot", |v| v.state.traction.total_current),
    ("TotalCurrent", |v| v.state.traction.line_current),
    ("Im", |v| v.state.traction.motor_current),
    ("ft", |v| v.state.traction.force),
    ("EngineVoltage", |v| v.state.traction.engine_voltage),
    ("enrot", |v| v.state.traction.revolutions),
    ("Vel", |v| v.state.body.speed),
    ("brakes.cylinderPressure", |v| {
        v.state.air.brakes.cylinder_pressure
    }),
    ("brakes.handBrakePosition", |v| {
        f64::from(v.state.air.brakes.levers.hand_brake)
    }),
];

/// The low voltage, the converter, the pantographs, the heating and the lights.
const ELECTRICS: &[Column] = &[
    ("lowVoltage.batteryOn", |v| {
        flag(v.state.electrics.low_voltage.battery_on)
    }),
    ("lowVoltage.batteryVoltage", |v| {
        v.state.electrics.low_voltage.battery_voltage
    }),
    ("lowVoltage.power110vAvailable", |v| {
        flag(v.state.electrics.low_voltage.power_110v)
    }),
    ("lowVoltage.power24vAvailable", |v| {
        flag(v.state.electrics.low_voltage.power_24v)
    }),
    ("lowVoltage.power24vVoltage", |v| {
        v.state.electrics.low_voltage.voltage_24v
    }),
    ("trainHeating.on", |v| flag(v.state.electrics.heating.on)),
    ("trainHeating.allow", |v| flag(v.state.electrics.heating.allowed)),
    ("converter.allow", |v| flag(v.state.electrics.converter.allowed)),
    ("converter.allowLocal", |v| {
        flag(v.state.electrics.converter.allowed_locally)
    }),
    ("converter.running", |v| flag(v.state.electrics.converter.running)),
    ("converter.overloaded", |v| {
        flag(v.state.electrics.converter.overloaded)
    }),
    ("converter.startDelayTimer", |v| {
        v.state.electrics.converter.start_delay
    }),
    ("pantographCircuit.frontVoltage", |v| {
        v.state.electrics.pantograph_circuit.voltage[End::Front]
    }),
    ("pantographCircuit.rearVoltage", |v| {
        v.state.electrics.pantograph_circuit.voltage[End::Rear]
    }),
    ("pantographCircuit.supplyVoltage", |v| {
        v.state.electrics.pantograph_circuit.supply_voltage
    }),
    ("pantographCircuit.allDown", |v| {
        flag(v.state.electrics.pantograph_circuit.all_down)
    }),
    ("pantographAir.valve.is_enabled", |v| {
        flag(v.state.electrics.pantograph_air.valve.enabled)
    }),
    ("pantographAir.valve.is_disabled", |v| {
        flag(v.state.electrics.pantograph_air.valve.disabled)
    }),
    ("pantographAir.valve.is_active", |v| {
        flag(v.state.electrics.pantograph_air.valve.active)
    }),
    ("pantographAir.volume", |v| {
        v.state.electrics.pantograph_air.volume
    }),
    ("pantographAir.pressure", |v| {
        v.state.electrics.pantograph_air.pressure
    }),
    ("pantographAir.compressorRunning", |v| {
        flag(v.state.electrics.pantograph_air.compressor_running)
    }),
    ("pantographAir.connectedToMainReservoir", |v| {
        flag(v.state.electrics.pantograph_air.connected_to_main)
    }),
    ("pantographAir.pressureSwitchActive", |v| {
        flag(v.state.electrics.pantograph_air.pressure_switch)
    }),
    ("pantographAir.pressureLockActive", |v| {
        flag(v.state.electrics.pantograph_air.pressure_lock)
    }),
    ("PowerCircuits.0.first", |v| {
        circuit(v, |v| &v.state.electrics.circuits.v24).0
    }),
    ("PowerCircuits.0.second", |v| {
        circuit(v, |v| &v.state.electrics.circuits.v24).1
    }),
    ("PowerCircuits.1.first", |v| {
        circuit(v, |v| &v.state.electrics.circuits.v110).0
    }),
    ("PowerCircuits.1.second", |v| {
        circuit(v, |v| &v.state.electrics.circuits.v110).1
    }),
    ("PowerCircuits.2.first", |v| {
        circuit(v, |v| &v.state.electrics.circuits.v3x400).0
    }),
    ("PowerCircuits.2.second", |v| {
        circuit(v, |v| &v.state.electrics.circuits.v3x400).1
    }),
    ("PowerCircuits.3.first", |v| {
        circuit(v, |v| &v.state.electrics.circuits.high).0
    }),
    ("PowerCircuits.3.second", |v| {
        circuit(v, |v| &v.state.electrics.circuits.high).1
    }),
    ("CompartmentLights.is_enabled", |v| {
        flag(v.state.electrics.lights.compartments.enabled)
    }),
    ("CompartmentLights.is_disabled", |v| {
        flag(v.state.electrics.lights.compartments.disabled)
    }),
    ("CompartmentLights.is_active", |v| {
        flag(v.state.electrics.lights.compartments.active)
    }),
    ("CompartmentLights.dimming", |v| {
        single(v.state.electrics.lights.compartment_dimming)
    }),
    ("CompartmentLights.intensity", |v| {
        single(v.state.electrics.lights.compartment_intensity)
    }),
    ("modernDimmerPosition", |v| {
        f64::from(v.state.electrics.lights.dimmer)
    }),
    ("air.compressor.running", |v| {
        flag(v.state.air.supply.compressor.running)
    }),
];

/// What every vehicle has at both ends.
const ENDS: &[Column] = &ends! {
    "pantographs." ".valve.is_enabled" => |v, end| flag(v.state.electrics.pantographs[end].valve.enabled);
    "pantographs." ".valve.is_disabled" => |v, end| flag(v.state.electrics.pantographs[end].valve.disabled);
    "pantographs." ".valve.is_active" => |v, end| flag(v.state.electrics.pantographs[end].valve.active);
    "pantographs." ".is_active" => |v, end| flag(v.state.electrics.pantographs[end].active);
    "pantographs." ".voltage" => |v, end| v.state.electrics.pantographs[end].voltage;
    "MotorBlowers." ".is_enabled" => |v, end| flag(v.state.traction.blowers[end].enabled);
    "MotorBlowers." ".is_disabled" => |v, end| flag(v.state.traction.blowers[end].disabled);
    "MotorBlowers." ".is_active" => |v, end| flag(v.state.traction.blowers[end].active);
    "MotorBlowers." ".revolutions" => |v, end| single(v.state.traction.blowers[end].revolutions);
    "MotorBlowers." ".stop_timer" => |v, end| single(v.state.traction.blowers[end].stop_timer);
    "Couplers." ".power_high.current" => |v, end| v.state.couplers[end].power.high.current;
    "Couplers." ".power_high.voltage" => |v, end| v.state.couplers[end].power.high.voltage;
    "Couplers." ".power_high.is_local" => |v, end| flag(v.state.couplers[end].power.high.local);
    "Couplers." ".power_high.is_live" => |v, end| flag(v.state.couplers[end].power.high.live);
    "Couplers." ".power_110v.current" => |v, end| v.state.couplers[end].power.v110.current;
    "Couplers." ".power_110v.voltage" => |v, end| v.state.couplers[end].power.v110.voltage;
    "Couplers." ".power_110v.is_local" => |v, end| flag(v.state.couplers[end].power.v110.local);
    "Couplers." ".power_110v.is_live" => |v, end| flag(v.state.couplers[end].power.v110.live);
    "Couplers." ".power_24v.current" => |v, end| v.state.couplers[end].power.v24.current;
    "Couplers." ".power_24v.voltage" => |v, end| v.state.couplers[end].power.v24.voltage;
    "Couplers." ".power_24v.is_local" => |v, end| flag(v.state.couplers[end].power.v24.local);
    "Couplers." ".power_24v.is_live" => |v, end| flag(v.state.couplers[end].power.v24.live);
};

/// Gives a vehicle the delays and the pressures of the brake the dice of the original gave it, and the air and the place of the
/// driver's valve which come of them. One not put down ready starts braked: `ready` tells.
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
    let pipe = of("brakePipe.pressure");
    distributor.init(&InitialState {
        pipe,
        pipe_high: individual.pipe_high_pressure,
        pipe_low: individual.pipe_low_pressure,
        cylinder: brakes.cylinder_pressure,
        delay: brakes.delay_setting,
    });
    *brakes.distributor = distributor;
    brakes.handle.init(pipe);
    brakes.control_reservoir_pressure = of("brakes.controlReservoirPressure");
    brakes.pipe_limiter_pressure = of("brakes.pipeLimiterPressure");
    brakes.equivalent_pipe_pressure = of("brakes.equivalentPipePressure");
    brakes.levers.handle = of("brakes.handlePosition") as i32;
    brakes.levers.handle_real = of("brakes.handlePositionReal");
    brakes.levers.handle_smooth = brakes.levers.handle_real;
    state.air.brake_pipe.pressure = pipe;
    state.air.brake_pipe.reservoir.fill(pipe);
}

/// Everything which is compared.
pub fn all() -> Vec<Column> {
    [CONTROLLERS, MAIN_CIRCUIT, ELECTRICS, ENDS].concat()
}

/// Does a scenario again and compares every column the run wrote.
fn as_the_original(scenario: &str, share: f64) {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return;
    };
    let scenarios = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let outcome = replay(scenario, &scenarios, &results, &installation, &all(), as_drawn);
    outcome.print(scenario);
    assert!(outcome.operations.1.is_empty(), "{:?}", outcome.operations.1);
    outcome.assert_within(share);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_are_started_from_nothing() {
    as_the_original("electrics_cold", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn power_goes_along_the_train() {
    as_the_original("electrics_line", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_kind_of_speed_control() {
    as_the_original("electrics_speed", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn controllers_of_every_kind() {
    as_the_original("electrics_controllers", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_rarer_switches() {
    as_the_original("electrics_switches", 1e-9);
}
