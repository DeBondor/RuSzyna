// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_traction.cpp, tests/unit/test_cab.cpp
//! The locomotives and the units of the game with their trains, by their definitions in the tests of the original.

use std::path::Path;

use rsz_brakes::HandlePosition;
use rsz_vehicle_def::fiz::EngineKind;

use super::approx;
use super::train::{Train, WIRE};
use crate::commands::VehicleCommand as C;
use crate::controllers::originals::Original;
use crate::traction::switches::dynamic_brake_available;
use crate::traction::{dynamic_brake_ratio, overload_relay_high_threshold};

/// A coach of 48 t.
const COACH: &str = "bdhpumn_v3/bdhpumn";

fn train(paths: &[&str], speed: f64) -> Option<Train> {
    let definitions = paths
        .iter()
        .map(|path| Original::fiz(path).map(|definition| definition.definition()));
    Some(Train::new(&definitions.collect::<Option<Vec<_>>>()?, speed))
}

/// Every vehicle the tests of the original know, by its path.
fn all_vehicles() -> Vec<String> {
    fn add(folder: &Path, root: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                add(&path, root, found);
            } else if path.extension().is_some_and(|extension| extension == "json") {
                let name = path.strip_prefix(root).expect("a path below").with_extension("");
                found.push(name.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let Some(sources) = std::env::var_os("RSZ_CPP_DIR") else {
        return Vec::new();
    };
    let root = Path::new(&sources).join("tests/unit/data/fiz");
    let mut found = Vec::new();
    add(&root, &root, &mut found);
    found
}

/// Started up, driven to full power, notched down, let roll and braked to a stop (`test::drive_cycle`).
fn cycle(path: &str) -> Option<String> {
    let mut train = Train::alone(&Original::fiz(path)?.definition());
    let drives = matches!(
        train.definition().engine(),
        EngineKind::ElectricSeriesMotor
            | EngineKind::ElectricInductionMotor
            | EngineKind::DieselEngine
            | EngineKind::DieselElectric
    );
    if train.definition().power() <= 1.0 || !drives {
        return None;
    }
    // Some don't get ready alone: the cars of a unit and the halves of a locomotive which take their power, air or battery
    // from another. The controls are gone through all the same.
    let _ = train.try_start_up();
    train.release_brakes();
    train.wait(30);
    train.forward();
    train.wait(2);
    for _ in 0..60 {
        if train.is_max_power() {
            break;
        }
        train.notch_up();
        train.wait(2);
    }
    train.wait(30);
    for _ in 0..20 {
        if !train.command(C::IncScndCtrl { speed: 1 }) {
            break;
        }
        train.wait(2);
    }
    train.wait(20);
    for _ in 0..20 {
        if !train.command(C::DecScndCtrl { speed: 1 }) {
            break;
        }
        train.wait(1);
    }
    for _ in 0..60 {
        if !train.notch_down() {
            break;
        }
        train.wait(1);
    }
    train.wait(10);
    train.handle_to(HandlePosition::FullService);
    train.wait(60);
    train.handle_to(HandlePosition::Running);
    train.wait(20);
    if !train.engine().traction.main.line_breaker.closed {
        return None;
    }
    let crawls = path == "sm31_v1/411d" || path == "tem2_v2/tem2a";
    let distance = train.engine().body.distance;
    let speed = train.engine().body.speed;
    // the road vehicle is only slowed down by a minute of full braking
    let stops = path != "road/man/nl293";
    let right = (distance > 0.2) != crawls && (speed < 0.5) == stops;
    (!right).then(|| format!("{path}: {distance} km, {speed} km/h"))
}

#[test]
#[ignore = "needs the C++ sources"]
fn every_vehicle_with_a_drive_starts_goes_to_full_power_and_is_braked_to_a_stop() {
    let paths = all_vehicles();
    let share = paths.len().div_ceil(8).max(1);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = paths
            .chunks(share)
            .map(|paths| scope.spawn(|| paths.iter().filter_map(|path| cycle(path)).collect::<Vec<_>>()))
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a run"))
            .collect()
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_line_breaker_opens_with_the_wire_lost_and_with_too_high_a_voltage() {
    // the voltage relays of the series motors and the limits of the induction motors: under MinV of the collector, or over
    // MaxV with the overvoltage protection, and over MaxV + 200 V for the induction motors
    for paths in [
        vec!["4e_v1/4e", COACH],
        vec!["et42_v2/112e-a", "et42_v2/112e-b", COACH],
        vec!["e186_v2/eu47", COACH],
    ] {
        let Some(mut train) = train(&paths, 0.0) else {
            return;
        };
        train.start_up();
        train.get_going();
        train.full_power(10);
        let closed = |train: &Train| train.engine().traction.main.line_breaker.closed;
        assert!(closed(&train), "{paths:?}");
        train.rig.voltage = 0.0;
        train.wait(5);
        assert!(!closed(&train), "{paths:?}");
        approx(train.engine().traction.motor_current, 0.0, 1e-5);
        train.rig.voltage = WIRE;
        train.notch_back(0);
        train.start_up();
        train.full_power(5);
        let collector = train
            .definition()
            .fiz
            .power
            .engine
            .collector()
            .expect("a collector")
            .clone();
        train.rig.voltage = collector.max_voltage + 300.0;
        train.wait(5);
        let holds =
            train.definition().engine() == EngineKind::ElectricSeriesMotor && !collector.overvoltage_relay;
        assert_eq!(closed(&train), holds, "{paths:?}");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_et42_at_the_high_current_setting_and_its_switched_electrodynamic_brake() {
    for high in [false, true] {
        let wagon = "3wl_v2/3wl";
        let paths = ["et42_v2/112e-a", "et42_v2/112e-b", wagon, wagon, wagon];
        let Some(mut train) = train(&paths, 0.0) else {
            return;
        };
        train.start_up();
        assert_eq!(train.command(C::CurrentSwitch { on: high }), high);
        // the relay takes the setting at the next step, with the controller at zero
        train.get_going();
        let threshold = train.definition().fiz.series.max_current_high;
        assert_eq!(train.engine().traction.max_current == threshold, high);
        assert_eq!(train.turn(|turn| overload_relay_high_threshold(turn)), high);
        train.full_power(60);
        // At the high setting the controller stops at the last series position: the motors of the halves stay in series, at
        // half the voltage each, for a heavy start, and the train crawls.
        let row = &train.definition().fiz.series.resistors[train.engine().controllers.main as usize];
        assert_eq!(row.branches > 1, !high);
        let speed = train.engine().body.speed;
        assert!(
            if high {
                speed > 30.0 && speed < 50.0
            } else {
                speed > 90.0 && speed < 110.0
            },
            "{speed}"
        );
        while train.command(C::DecMainCtrl { speed: 2 }) {}
        train.wait(2);
        assert!(train.command(C::DynamicBrakeSwitch { on: true }));
        train.wait(5);
        train.full_power(20);
        // The controller sets the strength of the brake. From the top speed of the low setting the current of the motors goes
        // over 300 A at the first position and the overload relay trips, leaving the train to roll; from that of the high one,
        // under 40 km/h, the brake stops the train.
        assert_eq!(train.engine().traction.fuse_blown, !high);
        assert_eq!(
            train.engine().body.speed < 1e-5,
            high,
            "{}",
            train.engine().body.speed
        );
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_relays_of_field_shunting_at_full_power_and_notched_back() {
    // Each kind of the automatic relays the diesel-electrics of the game have, run with a coach up to full shunting and
    // notched back through the positions where they let it go: by the current (0), by the speed alone (1, which keeps it at any
    // position), by the current at the last position only (41), by the position and the speed (45, 46).
    for (path, kind, stages) in [
        ("cd/754_v1/754", 0, [3, 3, 3, 0]),
        ("sm31_v1/411d", 1, [2, 2, 2, 2]),
        ("sm40_v1/sm40", 41, [1, 1, 1, 1]),
        ("su45_v2/301d", 45, [3, 2, 0, 0]),
        ("su46_v2/303d", 46, [4, 2, 0, 0]),
    ] {
        let Some(mut train) = train(&[path, COACH], 0.0) else {
            return;
        };
        train.start_up();
        assert_eq!(train.definition().fiz.diesel_electric.relay_type, kind);
        train.get_going();
        train.full_power(120);
        assert_eq!(
            train.engine().controllers.second,
            train.definition().fiz.control.second_positions,
            "{path}"
        );
        for (position, stage) in [11, 10, 7, 3].into_iter().zip(stages) {
            train.notch_back(position);
            train.wait(15);
            assert_eq!(train.engine().controllers.second, stage, "{path} at {position}");
        }
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_stages_of_the_electrodynamic_brake_of_the_ew58_by_the_positions_of_its_handle() {
    // The positions 1 to 5 of the FVE408 give the strength of the ep brake, whose whole part is the stage of the brake of the
    // motors: 1, 1, 2, 3, 3; over 100 km/h the motors brake at the first stage alone.
    let paths = ["ew58_v1/ew58-sa", "ew58_v1/ew58-d", "ew58_v1/ew58-sb"];
    let Some(mut train) = train(&paths, 115.0) else {
        return;
    };
    train.start_up();
    for (position, stage) in [(1, 1), (3, 2), (4, 3), (2, 1), (5, 3)] {
        train.cab(C::BrakeLevelSet {
            position: f64::from(position),
        });
        train.wait(6);
        // the cab is that of the first car, which has motors of its own
        let state = train.rig.state(train.ids[0]);
        assert_eq!(state.traction.tuhex.stage, stage, "position {position}");
        assert!(state.air.brakes.electrodynamic.on);
        assert!(state.traction.motor_current < 0.0);
    }
    train.handle_to(HandlePosition::Running);
    train.wait(10);
    assert_eq!(train.rig.state(train.ids[0]).traction.tuhex.stage, 0);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_eu47_holds_a_speed_and_brakes_by_its_motors() {
    let Some(mut train) = train(&["e186_v2/eu47", COACH, COACH], 0.0) else {
        return;
    };
    // With the blending, as in the game, the motors would brake the train down to a lower speed: the scenario `traction_speed`.
    train.blended = false;
    train.start_up();
    train.get_going();
    // the second controller sets the speed to hold: position 2 keeps the one set, 3 raises it by 10 km/h every SpeedCtrlDelay,
    // 4 sets the top speed, 1 lowers it, 0 drops it
    assert_eq!(train.definition().fiz.control.second_positions, 4);
    train.full_power(0);
    let held = |train: &Train| train.engine().controllers.speed_control.speed;
    for _ in 0..3 {
        train.command(C::IncScndCtrl { speed: 1 });
    }
    train.wait(3);
    train.command(C::DecScndCtrl { speed: 1 });
    train.wait(1);
    approx(held(&train), 60.0, 1e-5);
    train.wait(60);
    approx(train.engine().body.speed, 60.0, 0.01);
    train.command(C::DecScndCtrl { speed: 1 });
    // the original asks for 1.5 s and gets whole seconds, 2 of them
    train.wait(2);
    train.command(C::IncScndCtrl { speed: 1 });
    train.wait(1);
    approx(held(&train), 20.0, 1e-5);
    // a lower speed only takes the power off, the train rolls on
    train.wait(40);
    assert!(train.engine().body.speed > 50.0);
    train.command(C::IncScndCtrl { speed: 2 });
    train.wait(5);
    approx(held(&train), train.definition().fiz.body.max_speed, 1e-5);
    while train.command(C::DecScndCtrl { speed: 1 }) {}
    train.notch_back(0);
    train.wait(2);
    approx(held(&train), 0.0, 1e-5);
    // The independent brake sets the flag of the electrodynamic one, which keeps the air of the train brake out of the
    // cylinders, but the motors follow the train brake alone: the air of the independent brake does the braking.
    train.cab(C::IncLocalBrakeLevel { speed: 10.0 });
    train.wait(5);
    assert!(train.engine().air.brakes.electrodynamic.on);
    approx(train.engine().traction.motor_current, 0.0, 1e-5);
    assert!(train.engine().air.brakes.cylinder_pressure > 2.0);
    train.cab(C::DecLocalBrakeLevel { speed: 10.0 });
    train.wait(10);
    // braking back into the wire: at its usual voltage, and at its highest, over MaxV of the drive, where it lets less of the
    // current go back
    let highest = train
        .definition()
        .fiz
        .power
        .engine
        .collector()
        .expect("a collector")
        .max_voltage;
    for voltage in [WIRE, highest + 100.0] {
        train.rig.voltage = voltage;
        train.handle_to(HandlePosition::FullService);
        train.wait(6);
        assert!(train.engine().air.brakes.electrodynamic.on);
        assert!(train.engine().traction.motor_current < -100.0);
        assert_eq!(train.engine().traction.brake_excitation > 1.0, voltage > highest);
        train.handle_to(HandlePosition::Running);
        train.wait(6);
    }
    train.rig.voltage = WIRE;
    train.command(C::MainSwitch {
        on: false,
        scope: crate::types::Scope::Consist,
    });
    train.wait(5);
    approx(train.engine().traction.motor_current, 0.0, 1e-5);
}

#[test]
#[ignore = "needs the C++ sources"]
fn an_electrodynamic_brake_with_a_lever_of_its_own_leaves_the_local_brake_to_the_air() {
    // none of the vehicles of the game has one yet (SplitEDPneumaticBrake)
    let Some(eu47) = Original::fiz("e186_v2/eu47") else {
        return;
    };
    let coach = Original::fiz(COACH).expect("the coach").definition();
    let mut train = Train::new(&[eu47.definition(), coach.clone()], 100.0);
    assert!(!train.command(C::IncDynamicBrakeLevel { speed: 1.0 }));
    assert_eq!(train.turn(dynamic_brake_ratio), 0.0);

    let split = eu47.set("Cntrl", "SplitEDPneumaticBrake", "Yes").definition();
    assert!(split.fiz.brakes.dynamic.split_from_pneumatic);
    let mut train = Train::new(&[split, coach], 100.0);
    train.start_up();
    assert_eq!(train.definition().fiz.brakes.dynamic.controller_positions, 10);
    assert!(dynamic_brake_available(train.definition(), train.engine()));
    for _ in 0..5 {
        assert!(train.command(C::IncDynamicBrakeLevel { speed: 1.0 }));
    }
    approx(train.turn(dynamic_brake_ratio), 0.5, 1e-5);
    train.wait(10);
    assert!(train.engine().air.brakes.electrodynamic.on);
    let current = train.engine().traction.motor_current;
    assert!(current < -50.0, "{current}");
    assert!(train.engine().air.brakes.cylinder_pressure < 0.1);
    assert!(train.command(C::DynamicBrakeLevelSet { position: 2.0 }));
    assert_eq!(train.turn(dynamic_brake_ratio), 1.0);
    assert!(!train.command(C::IncDynamicBrakeLevel { speed: 1.0 }));
    train.wait(10);
    for _ in 0..20 {
        if !train.command(C::DecDynamicBrakeLevel { speed: 1.0 }) {
            break;
        }
    }
    approx(train.turn(dynamic_brake_ratio), 0.0, 1e-5);
    // the local brake no longer brings the motors in
    train.command(C::IncLocalBrakeLevel { speed: 10.0 });
    train.wait(5);
    assert!(train.engine().air.brakes.cylinder_pressure > 1.0);
}
