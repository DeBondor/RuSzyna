// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_dynamic_brake_diesel.cpp
//! The dynamic brake of a diesel-electric with a lever of its own. The one of the integrated controller needs a vehicle of
//! the game: `tests/diesel.rs` has it.

use rsz_brakes::HandlePosition;

use super::bench::{Bench, Fiz, SM31_BOOK, near};
use crate::commands::VehicleCommand;

/// The most force \[N\], the power of the resistors \[W\] and the speed of the whole force \[km/h\].
const FORCE: f64 = 120_000.0;
const POWER: f64 = 1_200_000.0;
const WHOLE: f64 = 40.0;

/// A resistor brake of direct current motors on the SM31: a lever of 8 steps, the force growing with the speed.
fn braking() -> Fiz {
    Fiz::of(SM31_BOOK).set("Cntrl", "DBPN", 8).engine(&[
        ("EDBrake", "Lever"),
        ("EDBrakeFmax", "120"),
        ("EDBrakePmax", "1200"),
        ("EDBrakeV0", "0"),
        ("EDBrakeV1", "40"),
    ])
}

/// Its force at full effort at the speed of the vehicle.
fn limit(bench: &Bench) -> f64 {
    let body = &bench.state().body;
    f64::min(FORCE, POWER / body.velocity.abs()) * f64::clamp(body.speed / WHOLE, 0.0, 1.0)
}

fn force(bench: &Bench) -> f64 {
    bench.state().traction.force
}

fn level(bench: &Bench) -> f64 {
    bench.state().diesel.dynamic_brake.level
}

fn lever(bench: &mut Bench, position: f64) -> bool {
    bench.command(VehicleCommand::DynamicBrakeLevelSet { position })
}

fn rolling(fiz: &Fiz, speed: f64) -> Bench {
    let mut bench = Bench::started(fiz, speed);
    bench.hold(speed, 5.0);
    bench
}

#[test]
fn without_its_definition_there_is_none() {
    let mut bench = rolling(&Fiz::of(SM31_BOOK), 50.0);
    lever(&mut bench, 1.0);
    bench.drive(5);
    assert_eq!((force(&bench), level(&bench)), (0.0, 0.0));
    assert!(!bench.state().air.brakes.electrodynamic.on);
}

#[test]
fn the_lever_brakes_with_the_power_off_and_the_engine_running() {
    let mut bench = rolling(&braking(), 60.0);
    let on = |bench: &Bench| bench.state().air.brakes.electrodynamic.on;
    bench.notch_up_held(60.0);
    assert!(lever(&mut bench, 1.0));
    bench.hold(60.0, 5.0);
    // the master controller at a power position keeps it off
    assert_eq!(level(&bench), 0.0);
    assert!(force(&bench) > 0.0 && !on(&bench));

    while bench.state().controllers.main > 0 {
        bench.notch(-1);
    }
    bench.hold(60.0, 4.0);
    assert_eq!(level(&bench), 1.0);
    assert!(on(&bench));
    near(-force(&bench), limit(&bench), 0.01);
    near(-force(&bench), POWER / (60.0 / 3.6), 0.01);
    let traction = &bench.state().traction;
    assert!(traction.motor_current > 0.0);
    // the engine works for its own machines only
    assert_eq!(traction.engine_voltage, 0.0);
    assert!(traction.engine_power < 100.0);

    // half the lever, on the rising part of the force
    bench.command(VehicleCommand::DecDynamicBrakeLevel { speed: 4.0 });
    near(
        bench.state().air.brakes.electrodynamic.controller,
        0.5,
        1e-9,
    );
    bench.hold(20.0, 10.0);
    near(-force(&bench), 0.25 * FORCE, 0.01);

    bench.main_switch(false);
    bench.drive(1);
    assert_eq!((force(&bench), level(&bench)), (0.0, 0.0));
    assert!(!on(&bench));
}

#[test]
fn it_follows_the_lever_at_its_rate() {
    let mut bench = rolling(&braking().set("Engine", "EDBrakeRate", 0.25), 50.0);
    lever(&mut bench, 1.0);
    bench.hold(50.0, 1.0);
    near(level(&bench), 0.25, 0.02);
    bench.hold(50.0, 1.0);
    near(level(&bench), 0.5, 0.02);
    lever(&mut bench, 0.0);
    bench.hold(50.0, 1.0);
    near(level(&bench), 0.25, 0.02);
}

#[test]
fn blended_the_train_brake_of_the_locomotive_lets_off() {
    for blending in [false, true] {
        let mut bench = rolling(
            &braking().set("Engine", "EDBrakeBlending", if blending { "Yes" } else { "No" }),
            70.0,
        );
        lever(&mut bench, 1.0);
        let braked = bench
            .state()
            .air
            .brakes
            .handle
            .position(HandlePosition::FullService);
        bench.command(VehicleCommand::BrakeLevelSet { position: braked });
        bench.hold(60.0, 6.0);
        assert_eq!(level(&bench), 1.0);
        assert!(bench.state().air.brake_pipe.pressure < 4.6);
        let cylinders = bench.state().air.brakes.cylinder_pressure;
        assert_eq!(
            cylinders < 0.2,
            blending,
            "{cylinders} bar, blending {blending}"
        );
    }
}

#[test]
fn without_a_fade_it_brings_the_vehicle_to_rest_and_leaves_it_there() {
    let fiz = braking().engine(&[("EDBrakeV1", "0"), ("EDBrakePmax", "0")]);
    let mut bench = rolling(&fiz, 20.0);
    lever(&mut bench, 1.0);
    for _ in 0..120 {
        if bench.state().body.velocity == 0.0 {
            break;
        }
        bench.drive(1);
    }
    assert!(bench.state().air.brakes.cylinder_pressure < 0.1);
    for _ in 0..5 {
        bench.drive(1);
        assert_eq!(bench.state().body.velocity, 0.0);
        assert_eq!(force(&bench), 0.0);
    }
    assert_eq!(level(&bench), 1.0);
}
