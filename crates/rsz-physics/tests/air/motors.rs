// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_controls.cpp
//! The brakes of vehicles whose motors brake too, and those of wheels which slip under power.

use rsz_brakes::HandlePosition;
use rsz_physics::VehicleCommand as C;
use rsz_physics::air::controls::anti_slipping_brake;
use rsz_physics::types::Scope;

use crate::driven::Driven;
use crate::train::assert_near;

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_electrodynamic_brake_takes_the_air_out_of_the_cylinders_of_an_ep09() {
    // the light, the medium, the high and the full application
    for steps in 0..4 {
        let paths = ["ep09_v2/104e", "bdhpumn_v3/bdhpumn", "bdhpumn_v3/bdhpumn"];
        let Some(mut driven) = Driven::new(&paths, 120.0) else {
            return;
        };
        driven.start_up();
        assert!(driven.train.state(0).electrics.low_voltage.power_110v);
        let first = driven.train.position(0, HandlePosition::FirstStep);
        driven.train.handle(0, first + f64::from(steps));
        driven.drive(10);
        let brakes = driven.train.brakes(0);
        let asked = brakes.distributor.electrodynamic_pressure();
        let current = driven.train.state(0).traction.motor_current;
        assert!(brakes.electrodynamic.on, "{steps}");
        assert!(current < -100.0, "{steps}: {current}");
        assert!(
            brakes.cylinder_pressure < 0.25 * asked,
            "{steps}: {} of {asked}",
            brakes.cylinder_pressure
        );
        driven.drive(110);
        let brakes = driven.train.brakes(0);
        assert_near(driven.train.state(0).body.speed, 0.0, 1e-5);
        assert_near(driven.train.state(0).traction.motor_current, 0.0, 1e-5);
        assert_eq!(
            brakes.electrodynamic.on,
            brakes.cylinder_pressure <= 2.1,
            "{steps}"
        );
        assert_near(
            brakes.cylinder_pressure,
            brakes.distributor.electrodynamic_pressure(),
            0.05,
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_motors_brake_by_the_electropneumatic_or_by_the_deeper_service_brake() {
    use HandlePosition as P;
    // the motors of the EW58 brake by the steps of the electropneumatic brake, those of the E6ACT by its distributor
    let trains = [
        (
            ["e6act_v2/e6acta", "bdhpumn_v3/bdhpumn", "bdhpumn_v3/bdhpumn"],
            100.0,
            false,
        ),
        (
            ["ew58_v1/ew58-sa", "ew58_v1/ew58-d", "ew58_v1/ew58-sb"],
            90.0,
            true,
        ),
    ];
    for (paths, speed, by_wire) in trains {
        let Some(mut driven) = Driven::new(&paths, speed) else {
            return;
        };
        driven.start_up();
        let current = |driven: &Driven| driven.train.state(0).traction.motor_current;
        driven.brake(P::EpBrake, 15);
        assert_eq!(driven.train.brakes(0).electrodynamic.on, by_wire, "{}", paths[0]);
        assert_eq!(
            current(&driven) < -100.0,
            by_wire,
            "{}: {}",
            paths[0],
            current(&driven)
        );
        driven.brake(P::EpHold, 5);
        driven.brake(P::FirstStep, 20);
        let first = driven.train.position(0, P::FirstStep);
        driven.train.handle(0, first + 1.0);
        driven.drive(15);
        // the pipe alone doesn't bring the motors of the EW58 in
        assert_eq!(
            current(&driven) < -50.0,
            !by_wire,
            "{}: {}",
            paths[0],
            current(&driven)
        );
        driven.brake(P::Running, 20);
        driven.brake(P::FullService, 40);
        driven.brake(P::Running, 20);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_switched_electrodynamic_brake_slows_a_train_the_pipe_stops() {
    for locomotive in [
        "ep09_v2/104e",
        "e186_v2/eu47",
        "e6act_v2/e6acta",
        "et22_v3/201e-rn",
    ] {
        let paths = [locomotive, "bdhpumn_v3/bdhpumn", "bdhpumn_v3/bdhpumn"];
        let Some(mut driven) = Driven::ready(&paths, 0.0) else {
            return;
        };
        for _ in 0..60 {
            driven.train.command(driven.engine, C::IncMainCtrl { speed: 1 });
            driven.drive(1);
        }
        driven.drive(30);
        driven.notch_down();
        let speed = driven.train.state(0).body.speed;
        assert!(speed > 40.0, "{locomotive}: {speed}");
        driven.cab(C::DynamicBrakeSwitch { on: true });
        driven.drive(5);
        driven.brake(HandlePosition::FullService, 40);
        assert!(driven.train.state(0).body.speed < speed, "{locomotive}");
        driven.cab(C::DynamicBrakeSwitch { on: false });
        driven.brake(HandlePosition::FullService, 30);
        driven.brake(HandlePosition::Running, 20);
        assert!(
            driven.has_stopped(),
            "{locomotive}: {}",
            driven.train.state(0).body.speed
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_anti_slip_brake_of_a_locomotive_on_a_slippery_track_lets_go_again() {
    for locomotive in ["4e_v1/4e", "e186_v2/eu47"] {
        let Some(mut driven) = Driven::ready(&[locomotive], 0.0) else {
            return;
        };
        driven.train.rig.track.friction = 0.04;
        let slips = |driven: &Driven| driven.train.state(0).body.wheels.slipping;
        let mut slipped = false;
        driven.full_power();
        for _ in 0..10 {
            driven.drive(1);
            slipped |= slips(&driven);
        }
        assert!(slipped, "{locomotive}");
        driven.cab(C::Sandbox {
            on: true,
            scope: Scope::Consist,
        });
        driven.drive(10);
        driven.cab(C::Sandbox {
            on: false,
            scope: Scope::Consist,
        });
        driven.cab(C::AntiSlippingButton);
        driven.train.turn(0, anti_slipping_brake);
        driven.drive(10);
        assert!(driven.train.state(0).body.speed > 5.0, "{locomotive}");
        driven.notch_down();
        driven.brake(HandlePosition::FullService, 60);
        assert!(driven.has_stopped(), "{locomotive}");
    }
}
