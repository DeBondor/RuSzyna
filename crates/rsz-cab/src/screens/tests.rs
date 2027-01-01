// SPDX-License-Identifier: MPL-2.0

use rsz_input::Command as C;
use rsz_pyhost::Value;
use rsz_vehicle_def::cab::CabPlace;
use rsz_vehicle_def::fiz::{EngineKind, SupplySystem};

use super::*;
use crate::bench::Bench;

fn with_screens(intervals: &'static [Option<i32>]) -> Bench {
    Bench::changed(|_, mmd| {
        let screen = |interval: &Option<i32>| ScreenDef {
            screen: Screen {
                target: "none".to_owned(),
                interval: *interval,
                ..Screen::default()
            },
            cab: CabPlace::Front,
        };
        mmd.cabs.front.as_mut().unwrap().screens = intervals.iter().map(screen).collect();
    })
}

#[test]
fn a_screen_is_drawn_as_often_as_it_says() {
    // as the player sets it, once a second, once, and quicker than the player allows
    let mut bench = with_screens(&[None, Some(1000), Some(-1), Some(-50)]);
    let due = |bench: &Bench| {
        let screens = bench.cab.screens().iter();
        screens.map(CabScreen::is_due).collect::<Vec<_>>()
    };
    assert_eq!(due(&bench), [true; 4], "each has a first picture");
    let draw_all = |bench: &mut Bench| {
        for screen in bench.cab.screens_mut() {
            screen.draw();
        }
    };
    draw_all(&mut bench);
    assert_eq!(due(&bench), [false; 4]);
    bench.run(0.07);
    assert_eq!(due(&bench), [false, false, false, true]);
    bench.run(0.2);
    assert_eq!(due(&bench), [true, false, false, true]);
    bench.run(1.0);
    assert_eq!(due(&bench), [true, true, false, true]);
    draw_all(&mut bench);
    assert_eq!(due(&bench), [false; 4]);
}

#[test]
fn touches_wait_for_the_next_picture() {
    let mut bench = with_screens(&[None]);
    let screen = &mut bench.cab.screens_mut()[0];
    screen.touch([0.2, 0.7]);
    screen.touch([f32::NAN, 0.0]);
    for _ in 0..1000 {
        screen.touch([0.5, 0.5]);
    }
    let touches = screen.draw();
    assert_eq!((touches[0], touches.len()), ([0.2, 0.7], MOST_TOUCHES));
    assert!(screen.draw().is_empty());
}

#[test]
fn the_scripts_are_told_the_state_of_the_vehicle() {
    let mut bench = Bench::new().powered();
    bench.click(C::ReverserIncrease);
    bench.hold(C::LineBreakerClose, 1.0);
    bench.click(C::HeadlightEnableLeft);
    bench.run(0.1);
    let mut facts = ScreenFacts::default();
    facts.door_counts.insert(bench.vehicles[0], 4);
    let state = bench.cab.screen_state(&bench.rig.fleet, &facts);
    assert!(state.power.has_24v && state.power.line_breaker.is_closed);
    assert!(state.power.high_voltage > 3000.0, "{}", state.power.high_voltage);
    assert_eq!(
        (
            state.cab,
            state.controllers.direction,
            state.controllers.main_positions
        ),
        (1, 1, 25)
    );
    assert_eq!(state.devices.lights, state.devices.train_lights);
    assert_ne!(state.devices.lights[0], 0);
    assert_eq!((state.cars.len(), state.cars[0].door_count), (1, 4));
    let values = state.values();
    for name in ["battery", "linebreaker", "direction", "velocity", "pantpress"] {
        assert!(
            format!("{values:?}").contains(name),
            "the scripts look for {name}"
        );
    }
}

#[test]
fn the_scripts_are_told_what_the_supply_is_set_to() {
    let mut bench = Bench::changed(|fiz, _| {
        fiz.engine.kind = EngineKind::ElectricInductionMotor;
        fiz.induction.supply_systems = vec![SupplySystem {
            number: 2,
            nominal_voltage: 15_000.0,
            min_voltage: 11_000.0,
            max_voltage: 17_250.0,
            ..SupplySystem::default()
        }];
    });
    let told = |bench: &Bench| {
        let values = bench
            .cab
            .screen_state(&bench.rig.fleet, &ScreenFacts::default())
            .values();
        ["line_current_limit", "supply_voltage_nominal"].map(|name| values.get(name).cloned())
    };
    let numbers = |of: [f64; 2]| of.map(|value| Some(Value::Float(value)));
    // none is in use yet, and no limit is set
    assert_eq!(told(&bench), numbers([0.0, 0.0]));
    let traction = &mut bench.rig.vehicle_mut(bench.vehicles[0]).state.traction;
    (traction.supply_system, traction.line_current_limit) = (2, 600.0);
    assert_eq!(told(&bench), numbers([600.0, 15_000.0]));
}

#[test]
fn a_train_is_told_car_by_car_from_the_cab_on() {
    let bench = Bench::train(3, Couplings(127), |_, _| {});
    let state = bench.cab.screen_state(&bench.rig.fleet, &ScreenFacts::default());
    let names: Vec<_> = state.cars.iter().map(|car| car.name.as_str()).collect();
    assert_eq!(names, ["vehicle 0", "vehicle 1", "vehicle 2"]);
    assert!(state.driver.train_length > 47.0, "{}", state.driver.train_length);
}
