// SPDX-License-Identifier: MPL-2.0
//! The air and the brakes of whole trains against the original: `tests/reference/run.sh` runs the scenarios `air_*` through
//! tools/cpp-reference first and tells where the results are.

mod support;

use std::path::Path;
use std::sync::Arc;

use rsz_brakes::distributors::InitialState;
use rsz_core::End;
use rsz_physics::Vehicle;
use support::folder;
use support::replay::{Column, replay};

fn flag(on: bool) -> f64 {
    f64::from(u8::from(on))
}

/// The share the forces and the speeds of a long train may be off. The air is the same to the bit; the friction of the blocks
/// comes of a power whose last bit differs from the library of the original, and the couplers of a train which stops make more
/// of it.
const LONG_TRAIN: f64 = 1e-7;

/// The movement, the pipes, the reservoirs and all the brakes keep.
const COLUMNS: &[Column] = &[
    ("Vel", |v| v.state.body.speed),
    ("travelSpeed", |v| v.state.body.velocity),
    ("physicActivation", |v| flag(v.state.body.awake)),
    ("brakingForce", |v| v.state.body.forces.braking),
    ("nrotValue", |v| v.state.body.wheels.revolutions),
    ("slippingWheels", |v| flag(v.state.body.wheels.slipping)),
    ("Couplers.0.CForce", |v| v.state.couplers[End::Front].force),
    ("Couplers.1.CForce", |v| v.state.couplers[End::Rear].force),
    ("brakePipe.pressure", |v| v.state.air.brake_pipe.pressure),
    ("brakePipe.reservoir.Vol", |v| {
        v.state.air.brake_pipe.reservoir.volume()
    }),
    ("mainPipe.pressure", |v| v.state.air.main_pipe.pressure),
    ("mainPipe.reservoir.Vol", |v| {
        v.state.air.main_pipe.reservoir.volume()
    }),
    ("air.mainReservoirPressure", |v| {
        v.state.air.supply.main_reservoir_pressure
    }),
    ("air.compressedVolume", |v| v.state.air.supply.compressed_volume),
    ("air.compressor.running", |v| {
        flag(v.state.air.supply.compressor.running)
    }),
    ("air.compressor.allow", |v| {
        flag(v.state.air.supply.compressor.allowed)
    }),
    ("air.compressor.governorLock", |v| {
        flag(v.state.air.supply.compressor.governor_locked)
    }),
    ("air.compressor.powerTime", |v| {
        v.state.air.supply.compressor.power_time
    }),
    ("air.compressor.listPosition", |v| {
        f64::from(v.state.air.supply.compressor.preset)
    }),
    ("brakes.distributor.BrakeCyl.Vol", |v| {
        v.state.air.brakes.distributor.base().cylinder.air.volume()
    }),
    ("brakes.distributor.BrakeRes.Vol", |v| {
        v.state.air.brakes.distributor.base().auxiliary.volume()
    }),
    ("brakes.distributor.ValveRes.Vol", |v| {
        v.state.air.brakes.distributor.base().chamber.volume()
    }),
    ("brakes.distributor.BrakeStatus", |v| {
        f64::from(v.state.air.brakes.distributor.base().status.bits())
    }),
    ("brakes.distributor.UniversalFlag", |v| {
        f64::from(v.state.air.brakes.distributor.base().buttons.bits())
    }),
    ("brakes.cylinderPressure", |v| {
        v.state.air.brakes.cylinder_pressure
    }),
    ("brakes.cylinderPressureRate", |v| {
        v.state.air.brakes.cylinder_pressure_rate
    }),
    ("brakes.controlReservoirPressure", |v| {
        v.state.air.brakes.control_reservoir_pressure
    }),
    ("brakes.independentCylinderPressure", |v| {
        v.state.air.brakes.independent_cylinder_pressure
    }),
    ("brakes.equivalentPipePressure", |v| {
        v.state.air.brakes.equivalent_pipe_pressure
    }),
    ("brakes.pipeLimiterPressure", |v| {
        v.state.air.brakes.pipe_limiter_pressure
    }),
    ("brakes.reservoirAir", |v| v.state.air.brakes.reservoir_air),
    ("brakes.driverValveFlow", |v| v.state.air.brakes.handle_flow),
    ("brakes.independentValveFlow", |v| {
        v.state.air.brakes.independent_flow
    }),
    ("brakes.emergencyValve.open", |v| {
        flag(v.state.air.brakes.emergency_valve.open)
    }),
    ("brakes.emergencyValve.flow", |v| {
        v.state.air.brakes.emergency_valve.flow
    }),
    ("brakes.pipeLock.locked", |v| {
        flag(v.state.air.brakes.pipe_lock.locked)
    }),
    ("brakes.pipeLock.unlockPressed", |v| {
        flag(v.state.air.brakes.pipe_lock.unlock_pressed)
    }),
    ("brakes.alarmChain", |v| flag(v.state.air.brakes.alarm_chain)),
    ("brakes.delaySetting", |v| {
        f64::from(v.state.air.brakes.delay_setting.bits())
    }),
    ("brakes.unitForce", |v| v.state.air.brakes.unit_force),
    ("brakes.antiSlipTimer", |v| v.state.air.brakes.anti_slip_timer),
    ("brakes.handlePosition", |v| {
        f64::from(v.state.air.brakes.levers.handle)
    }),
    ("brakes.handlePositionReal", |v| {
        v.state.air.brakes.levers.handle_real
    }),
    ("brakes.independentPosition", |v| {
        v.state.air.brakes.levers.independent
    }),
    ("brakes.independentPositionEim", |v| {
        v.state.air.brakes.levers.independent_eim
    }),
    ("brakes.electrodynamic.emuWorking", |v| {
        flag(v.state.air.brakes.electrodynamic.unit_works)
    }),
    ("brakes.blending.epCorrectionTimer", |v| {
        v.state.air.brakes.blending.ep_correction_timer
    }),
    ("brakes.blending.edDelayTimer", |v| {
        v.state.air.brakes.blending.ed_delay_timer
    }),
    ("brakes.holding.releaseTimer", |v| {
        v.state.air.brakes.holding_release_timer
    }),
    ("brakes.spring.pressure", |v| v.state.air.brakes.spring.pressure),
    ("brakes.spring.cylinder.Vol", |v| {
        v.state.air.brakes.spring.cylinder.volume()
    }),
    ("brakes.spring.activate", |v| {
        flag(v.state.air.brakes.spring.activate)
    }),
    ("brakes.spring.shutOff", |v| {
        flag(!v.state.air.brakes.spring.connected)
    }),
    ("brakes.spring.isReady", |v| flag(v.state.air.brakes.spring.ready)),
    ("brakes.spring.isActive", |v| {
        flag(v.state.air.brakes.spring.active)
    }),
    ("EpForce", |v| v.state.air.brakes.ep_force),
    ("eimic", |v| v.state.controllers.integrated.demand),
    ("eimicReal", |v| v.state.controllers.integrated.effective),
    ("eim_localbrake", |v| v.state.controllers.integrated.local_brake),
    ("ShuntMode", |v| flag(v.state.controllers.shunt_mode)),
    ("ShuntModeAllow", |v| flag(v.state.controllers.shunt_mode_allowed)),
    ("anPos", |v| v.state.controllers.analog),
    // what drives the brakes from the other parts of the vehicle
    ("mainCtrlPos", |v| f64::from(v.state.controllers.main)),
    ("Im", |v| v.state.traction.motor_current),
    ("lineBreaker.closed", |v| {
        flag(v.state.traction.main.line_breaker.closed)
    }),
];

/// Gives a vehicle what the dice of the original gave it, the pressures of the released and of the fully braked pipe, and the
/// air which comes of them; and the driver's valve where the original put it: in the running position
/// for a cab with a driver, which `Vehicle::new` doesn't do yet.
fn as_drawn(vehicle: &mut Vehicle, value: &dyn Fn(&str) -> Option<f64>) {
    let of = |name: &str| value(name).unwrap_or_else(|| panic!("no {name}"));
    let definition = Arc::clone(vehicle.definition());
    let mut distributor = definition.brakes.make_distributor();
    let state = &mut vehicle.state;
    let individual = &mut state.individual;
    individual.pipe_high_pressure = of("brakes.config.pipeHighPressure");
    individual.pipe_low_pressure = of("brakes.config.pipeLowPressure");
    let brakes = &mut state.air.brakes;
    let released = brakes.cylinder_pressure == 0.0;
    distributor.init(&InitialState {
        pipe: if released {
            individual.pipe_high_pressure
        } else {
            individual.pipe_low_pressure
        },
        pipe_high: individual.pipe_high_pressure,
        pipe_low: individual.pipe_low_pressure,
        cylinder: brakes.cylinder_pressure,
        delay: brakes.delay_setting,
    });
    *brakes.distributor = distributor;
    brakes.control_reservoir_pressure = of("brakes.controlReservoirPressure");
    brakes.pipe_limiter_pressure = of("brakes.pipeLimiterPressure");
    brakes.equivalent_pipe_pressure = of("brakes.equivalentPipePressure");
    brakes.handle.init(if released {
        individual.pipe_high_pressure
    } else {
        individual.pipe_low_pressure
    });
    brakes.levers.handle = of("brakes.handlePosition") as i32;
    brakes.levers.handle_real = of("brakes.handlePositionReal");
    brakes.levers.handle_smooth = brakes.levers.handle_real;
    let table = &definition.fiz.brakes.pressure_table;
    let entry = table.get(&brakes.levers.handle);
    // a handle put down cut off isn't moved: see BrakeLevers::table_pressure
    let moved = brakes.levers.handle_real != -2.0;
    brakes.levers.table_pressure = entry.filter(|_| moved).map_or(0.0, |entry| entry.pipe);
    let pipe = &mut state.air.brake_pipe;
    pipe.pressure = of("brakePipe.pressure");
    pipe.reservoir.fill(pipe.pressure);
}

fn as_the_original(scenario: &str, share: f64) {
    as_the_original_in(scenario, share, COLUMNS);
}

fn as_the_original_in(scenario: &str, share: f64, columns: &[Column]) {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return;
    };
    let scenarios = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let outcome = replay(scenario, &scenarios, &results, &installation, columns, as_drawn);
    outcome.print(scenario);
    outcome.assert_within(share);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_long_freight_train_brakes_in_steps() {
    as_the_original("air_steps", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_kind_of_distributor_in_a_train() {
    as_the_original("air_valves", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_is_filled_through_both_hoses() {
    as_the_original("air_filling", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_independent_brake() {
    as_the_original("air_independent", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pipe_wakes_wagons_at_rest() {
    as_the_original("air_asleep", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_emergency_brakes_open_the_pipe() {
    as_the_original("air_emergency", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_cab_nobody_activated_brakes() {
    as_the_original("air_inactive_cab", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_spring_brakes() {
    as_the_original("air_spring", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_electropneumatic_brake_by_wire() {
    as_the_original("air_wire", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_brakes_blended_along_a_consist() {
    as_the_original("air_blending", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_compressors_and_their_governors() {
    as_the_original("air_compressors", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_buttons_and_the_releasers() {
    as_the_original("air_buttons", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn wheels_which_slide_and_slip() {
    as_the_original("air_slippery", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_shared_independent_brake_and_the_settings() {
    as_the_original("air_shared", LONG_TRAIN);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_with_its_locomotive_in_the_middle_in_long_steps() {
    // the average pressure of the pipe is worked out for all drivers before any vehicle moves, as the game does it with
    // physics.parallelupdate; the program of the reference takes it as the vehicles before that of the driver have moved
    let average = "brakes.equivalentPipePressure";
    let columns: Vec<Column> = COLUMNS
        .iter()
        .filter(|(name, _)| *name != average)
        .copied()
        .collect();
    as_the_original_in("air_order", LONG_TRAIN, &columns);
}
