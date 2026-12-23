// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_diesel.cpp, tests/unit/test_dynamic_brake_diesel.cpp
//! The cases of the original with vehicles of the game, read from an installation in `RSZ_MASZYNA_DIR`; without it these
//! tests have nothing to do.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::{DynamicBrakeControl, EngineKind, FizDef, read_fiz};

use super::bench::{Bench, near};
use crate::commands::VehicleCommand;
use crate::definition::VehicleDefinition;
use crate::settings::Settings;
use crate::state::Driver;

struct Installation(PathBuf);

impl Files for Installation {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// A definition by its path below `dynamic/pkp`, changed; none without an installation.
fn changed(path: &str, change: impl FnOnce(&mut FizDef)) -> Option<Arc<VehicleDefinition>> {
    let installation = Installation(std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?);
    let (folder, name) = path.rsplit_once('/').unwrap();
    let mut fiz = read_fiz(
        &installation,
        &format!("dynamic/pkp/{folder}/"),
        &format!("{name}.fiz"),
        &Diagnostics::default(),
    )
    .unwrap_or_else(|error| panic!("{path}: {error}"));
    change(&mut fiz);
    Some(VehicleDefinition::new(name, fiz).unwrap())
}

/// Standing braked, as the original's `test::vehicle` puts one down, with its water, oil and engine at a temperature.
fn standing(path: &str, temperature: Option<f32>) -> Option<Bench> {
    let mut bench = Bench::put(Settings::default(), changed(path, |_| {})?, 0.0);
    if let Some(value) = temperature {
        bench.command(VehicleCommand::DieselHeatSet { value });
    }
    Some(bench)
}

/// With somebody at the controls, without whom an integrated controller asks for nothing.
fn driven(mut bench: Bench) -> Bench {
    let driver = Driver {
        person: true,
        primary: true,
    };
    bench.rig.fleet.set_driver(bench.id, Some(driver));
    bench
}

/// The brakes off, the direction forward and 20 s for the air.
fn get_going(bench: &mut Bench) {
    bench.release_brakes();
    bench.forward();
    bench.drive(20);
}

/// Every position, a second each, and so many seconds more.
fn full_power(bench: &mut Bench, seconds: u32) {
    bench.notch_up();
    bench.drive(seconds);
}

/// The master controller to a position, a step a time.
fn controller_to(bench: &mut Bench, position: i32) {
    while bench.state().controllers.main > position && bench.notch(-1) {}
    while bench.state().controllers.main < position && bench.notch(1) {}
}

fn effective(bench: &Bench) -> f64 {
    bench.state().controllers.integrated.effective
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_engine_too_cold_to_start_is_warmed_by_its_heater() {
    // one without a least temperature of its water starts at any
    for (path, starts) in [
        ("su45_v2/301d", false),
        ("sm42_v1/6d1", false),
        ("st44_v2/m62-1151", true),
    ] {
        let Some(mut bench) = standing(path, Some(-10.0)) else {
            return;
        };
        assert_eq!(bench.start_up(300), starts, "{path}");
        assert_eq!(bench.state().diesel.heat.fault, !starts, "{path}");
        assert!(bench.state().diesel.water_heater.active, "{path}");
        bench.drive(1200);
        let heat = &bench.state().diesel.heat;
        assert!(!heat.fault, "{path}");
        assert!(
            heat.water_temperature > 50.0,
            "{path}: {}",
            heat.water_temperature
        );
        assert!(bench.start_up(300), "{path}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_engine_started_hot_is_cooled_at_full_power() {
    // those with a second circuit are over its highest temperature at 88 degrees
    for (path, starts) in [
        ("su45_v2/301d", false),
        ("sm42_v1/6d1", true),
        ("st44_v2/m62-1151", false),
    ] {
        let Some(mut bench) = standing(path, Some(88.0)) else {
            return;
        };
        assert_eq!(bench.start_up(300), starts, "{path}");
        assert_eq!(bench.state().diesel.heat.fault, !starts, "{path}");
        if starts {
            get_going(&mut bench);
            full_power(&mut bench, 300);
            assert!(bench.speed() > 50.0, "{path}: {} km/h", bench.speed());
            let highest = bench.definition().fiz.diesel.heat.water.max;
            let heat = &bench.state().diesel.heat;
            assert!(heat.shutters && heat.water_temperature < highest);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_engine_over_its_highest_temperature_keeps_from_starting() {
    for highest in [-1.0, 80.0] {
        let Some(definition) = changed("sm42_v1/6d1", |fiz| {
            fiz.diesel.heat.engine_max_temperature = highest;
        }) else {
            return;
        };
        let mut bench = Bench::put(Settings::default(), definition, 0.0);
        bench.command(VehicleCommand::DieselHeatSet { value: 88.0 });
        let hot = highest > 0.0;
        assert_eq!(bench.start_up(300), !hot);
        let heat = &bench.state().diesel.heat;
        assert_eq!((heat.engine_is_hot, heat.fault), (hot, hot));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_railbus_goes_through_its_converter_its_gears_and_its_retarder() {
    let Some(mut bench) = standing("21xm_v1/214ma", None).map(driven) else {
        return;
    };
    assert!(bench.start_up(300));
    get_going(&mut bench);
    full_power(&mut bench, 60);
    let gears = bench.definition().fiz.control.second_positions;
    assert_eq!(bench.state().controllers.main, 5);
    near(effective(&bench), 1.0, 1e-9);
    assert!(bench.state().diesel.converter.locked_up);
    assert_eq!(bench.state().controllers.second_actual, gears);
    // from the power (5) over holding it (4) and neutral (3) through the retarder (2) to the air brake (1, 0)
    for (demand, retards, air) in [
        (1.0, false, false),
        (0.0, false, false),
        (-1.0, true, false),
        (0.0, false, true),
    ] {
        bench.notch(-1);
        bench.drive(8);
        let position = bench.state().controllers.main;
        near(effective(&bench), demand, 1e-9);
        let retarder = &bench.state().diesel.retarder;
        assert_eq!(retarder.fill > 0.99, retards, "position {position}");
        assert_eq!(retarder.torque > 1000.0, retards, "position {position}");
        let cylinders = bench.state().air.brakes.cylinder_pressure;
        assert_eq!(cylinders > 2.0, air, "position {position}: {cylinders} bar");
    }
    bench.notch(-1);
    bench.drive(30);
    near(bench.speed(), 0.0, 1e-3);
    // the gears went down with the speed
    assert!(bench.state().controllers.second_actual < gears);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_shunt_mode_goes_on_and_off_with_the_controller_at_zero() {
    let Some(mut bench) = standing("sm42_v1/6d1", None) else {
        return;
    };
    assert!(bench.start_up(300));
    let shunts = |bench: &Bench| bench.state().controllers.shunt_mode;
    assert!(bench.state().controllers.shunt_mode_allowed && !shunts(&bench));
    assert!(bench.command(VehicleCommand::CurrentSwitch { on: true }) && shunts(&bench));
    get_going(&mut bench);
    bench.command(VehicleCommand::SetAnPos { position: 0.5 });
    assert!(bench.notch(1));
    bench.drive(60);
    assert!(bench.speed() > 1.0, "{} km/h", bench.speed());
    // not with the controller out of its zero position
    assert!(!bench.command(VehicleCommand::CurrentSwitch { on: false }) && shunts(&bench));
    while bench.state().controllers.main > 0 && bench.notch(-1) {
        bench.drive(1);
    }
    assert!(bench.command(VehicleCommand::CurrentSwitch { on: false }) && !shunts(&bench));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn no_vehicle_of_the_game_has_a_dynamic_brake_of_its_diesel_engine() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let mut electrics = 0;
    let mut open = vec![root.join("dynamic")];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
                continue;
            }
            if path.extension().is_none_or(|ending| ending != "fiz") {
                continue;
            }
            let below = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let (folder, name) = below.rsplit_once('/').unwrap();
            let read = read_fiz(
                &Installation(root.clone()),
                &format!("{folder}/"),
                name,
                &Diagnostics::default(),
            );
            let Ok(fiz) = read else { continue };
            assert_eq!(
                fiz.diesel_electric.dynamic_brake.control,
                DynamicBrakeControl::None,
                "{below}"
            );
            electrics += i32::from(fiz.engine.kind == EngineKind::DieselElectric);
        }
    }
    println!("{electrics} diesel-electrics");
    assert!(electrics > 0);
}

/// The BR285 with a dynamic brake: 150 kN up to the power limit of 2000 kW at 48 km/h, fading out under 6 km/h.
fn br285(brakes: bool) -> Option<Bench> {
    let definition = changed("br285_v1/br285", |fiz| {
        if brakes {
            let brake = &mut fiz.diesel_electric.dynamic_brake;
            brake.control = DynamicBrakeControl::Controller;
            brake.max_force = 150_000.0;
            brake.max_power = 2_000_000.0;
            brake.fade_low = 2.0;
            brake.fade_high = 6.0;
        }
    })?;
    let mut bench = driven(Bench::put(Settings::default(), definition, 0.0));
    assert!(bench.start_up(300));
    get_going(&mut bench);
    Some(bench)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_a_dynamic_brake_the_braking_positions_brake_nothing() {
    let Some(mut bench) = br285(false) else { return };
    full_power(&mut bench, 40);
    let before = bench.speed();
    assert!(before > 30.0, "{before} km/h");
    controller_to(&mut bench, 0);
    bench.drive(15);
    near(effective(&bench), -1.0, 1e-9);
    assert_eq!(bench.state().traction.force, 0.0);
    assert!(!bench.state().air.brakes.electrodynamic.on);
    // with the brake below it would lose more than 30 km/h
    assert!(bench.speed() > before - 12.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_controller_of_the_br285_brakes_through_its_motors() {
    let Some(mut bench) = br285(true) else { return };
    full_power(&mut bench, 60);
    assert!(bench.speed() > 60.0, "{} km/h", bench.speed());
    let limit = |bench: &Bench| {
        let body = &bench.state().body;
        f64::min(150_000.0, 2_000_000.0 / body.velocity.abs())
            * f64::clamp((body.speed - 2.0) / 4.0, 0.0, 1.0)
    };
    let force = |bench: &Bench| -bench.state().traction.force;
    let level = |bench: &Bench| bench.state().diesel.dynamic_brake.level;
    let on = |bench: &Bench| bench.state().air.brakes.electrodynamic.on;

    // braking harder
    controller_to(&mut bench, 0);
    bench.drive(10);
    near(effective(&bench), -1.0, 1e-9);
    near(level(&bench), 1.0, 1e-9);
    assert!(on(&bench) && bench.speed() > 6.0);
    near(force(&bench), limit(&bench), 0.01);
    assert!(bench.state().traction.motor_current > 0.0);
    assert_eq!(bench.state().traction.engine_voltage, 0.0);
    assert!(bench.state().air.brakes.cylinder_pressure < 0.1);

    // letting off to half of it, and holding that
    controller_to(&mut bench, 2);
    for _ in 0..20 {
        if effective(&bench) >= -0.5 {
            break;
        }
        bench.drive(1);
    }
    controller_to(&mut bench, 1);
    bench.drive(2);
    let held = effective(&bench);
    near(held, -0.5, 0.35);
    bench.drive(5);
    near(effective(&bench), held, 1e-9);
    near(level(&bench), -held, 0.01);

    // to the stop: under the power limit the force holds, then it fades out
    controller_to(&mut bench, 0);
    let slower_than = |bench: &mut Bench, speed: f64| {
        for _ in 0..120 {
            if bench.speed() <= speed {
                break;
            }
            bench.drive(1);
        }
    };
    slower_than(&mut bench, 20.0);
    assert!((6.0..40.0).contains(&bench.speed()), "{} km/h", bench.speed());
    near(force(&bench), 150_000.0, 0.01);
    slower_than(&mut bench, 4.0);
    assert!(force(&bench) < 150_000.0 * 0.6);
    slower_than(&mut bench, 1.5);
    assert_eq!(force(&bench), 0.0);
    // it holds no train: that is left to the air brake
    assert!(!on(&bench) && bench.speed() > 0.1);
}
