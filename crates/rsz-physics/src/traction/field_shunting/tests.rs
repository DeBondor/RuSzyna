// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp, tests/unit/test_st44.cpp
//! The relays by themselves, and each `RelayType` on a vehicle at the edges of its conditions.

use rsz_vehicle_def::fiz::{EngineKind, FizDef};

use super::*;
use crate::event::Event;
use crate::traction::tests::bench::Bench;

/// The relays of the SM31 in its book: 272.5 A up, 180 A down, 3 s to go up a stage.
fn book() -> fiz::ShuntCurrentRelay {
    fiz::ShuntCurrentRelay {
        block: 272.5,
        release: 180.0,
        delay: 3.0,
        speed_hysteresis: 2.0,
    }
}

#[test]
fn the_current_relay_picks_up_and_drops_out_with_its_hysteresis() {
    let (config, mut relay) = (book(), ShuntCurrentRelay::default());
    let mut input = CurrentRelayInputs {
        motor_current: 300.0,
        speed: 35.0,
        stage: 1,
        stages: 2,
        up_speed: 43.0,
        down_speed: 28.0,
        dt: 0.05,
    };
    // the excitation is at its minimum while a stage waits to go up
    let at_least = |relay: &ShuntCurrentRelay| relay.pending > 0;
    // picked up: back to the full field, after the moment going down takes
    assert_eq!(relay.update(&config, &input), 1);
    assert!(relay.blocked);
    input.motor_current = 200.0; // between the two currents: still picked up
    assert_eq!(relay.update(&config, &input), 0);
    input.stage = 0;
    input.up_speed = 30.0;
    assert_eq!(relay.update(&config, &input), 0);
    assert!(relay.blocked && !at_least(&relay));
    input.motor_current = 180.0; // dropped out: the stage waits its 3 s
    assert_eq!(relay.update(&config, &input), 0);
    assert!(!relay.blocked && at_least(&relay));
    let mut steps = 1;
    while relay.update(&config, &input) == 0 {
        steps += 1;
        assert!(steps < 100);
    }
    steps += 1;
    assert!((f64::from(steps) * input.dt - 3.0).abs() < 0.08, "{steps} steps");
    assert!(!at_least(&relay));
}

#[test]
fn down_by_the_speed_at_the_threshold_of_going_down_its_hysteresis_in_it_already() {
    let (config, mut relay) = (book(), ShuntCurrentRelay::default());
    // the contact closes at 30 km/h and opens at 28
    let mut input = CurrentRelayInputs {
        motor_current: 100.0,
        speed: 28.5,
        stage: 1,
        stages: 2,
        up_speed: 43.0,
        down_speed: 28.0,
        dt: 0.05,
    };
    for _ in 0..10 {
        assert_eq!(relay.update(&config, &input), 1);
    }
    input.speed = 28.0;
    assert_eq!(relay.update(&config, &input), 1);
    // going down leaves the excitation as it is
    assert!(relay.pending <= 0);
    assert_eq!(relay.update(&config, &input), 0); // 0.1 s
}

#[test]
fn a_waiting_stage_holds_on_over_the_hysteresis_of_its_contact() {
    let (config, mut relay) = (book(), ShuntCurrentRelay::default());
    let mut input = CurrentRelayInputs {
        motor_current: 100.0,
        speed: 30.0,
        stage: 0,
        stages: 2,
        up_speed: 30.0,
        down_speed: 0.0,
        dt: 1.0,
    };
    assert_eq!(relay.update(&config, &input), 0);
    input.speed = 28.0;
    assert_eq!(relay.update(&config, &input), 0);
    assert_eq!(relay.timer, 2.0);
    // under it the wait is over, and starts anew
    input.speed = 27.9;
    assert_eq!(relay.update(&config, &input), 0);
    assert_eq!((relay.pending, relay.timer), (0, 0.0));
    input.speed = 29.0;
    assert_eq!(relay.update(&config, &input), 0);
    assert_eq!(relay.pending, 0);
}

#[test]
fn without_its_current_there_is_no_current_relay_and_no_delay() {
    let (config, mut relay) = (fiz::ShuntCurrentRelay::default(), ShuntCurrentRelay::default());
    let input = CurrentRelayInputs {
        motor_current: 5000.0,
        speed: 31.0,
        stage: 0,
        stages: 2,
        up_speed: 30.0,
        down_speed: 0.0,
        dt: 0.01,
    };
    assert_eq!(relay.update(&config, &input), 1);
    assert!(!relay.blocked && relay.pending == 0);
}

/// The relays of the ST44.
fn resistance_relays() -> fiz::ShuntResistanceRelay {
    fiz::ShuntResistanceRelay {
        pick_up: [0.2116, 0.2509],
        drop_out: [0.098, 0.1067],
        ..fiz::ShuntResistanceRelay::default()
    }
}

#[test]
fn the_resistance_of_the_generator_shunts_the_field_up_and_back_with_the_delay() {
    let config = resistance_relays();
    let (mut timer, mut stage) = (0.0, 0);
    // at 35 km/h: 2450 A at 520 V, over the pick-up of the first stage; the second waits for its own
    for (voltage, current, steps, expected) in [
        (520.0, 2450.0, 99, 0),
        (520.0, 2450.0, 51, 1),
        (566.0, 2250.0, 200, 2),
        (350.0, 3500.0, 200, 1),
    ] {
        for _ in 0..steps {
            let input = ResistanceRelayInputs {
                voltage,
                current,
                stage,
                last_stage: 2,
                dt: 0.01,
            };
            stage = update_resistance_relay(&config, &mut timer, &input);
        }
        assert_eq!(stage, expected, "{voltage} V, {current} A");
    }
}

#[test]
fn a_stage_which_doesnt_drop_out_under_its_pick_up_or_has_none_shunts_nothing() {
    let mut config = fiz::ShuntResistanceRelay {
        pick_up: [0.2116, 0.0],
        drop_out: [0.098, 0.0],
        delay: 0.0,
        ..fiz::ShuntResistanceRelay::default()
    };
    assert_eq!(relayed_stages(&config), 1);
    let after = |stage: i32, current: f64| {
        let input = ResistanceRelayInputs {
            voltage: 560.0,
            current,
            stage,
            last_stage: 2,
            dt: 0.01,
        };
        update_resistance_relay(&config, &mut 0.0, &input)
    };
    // only the first value given: the second stage has no relay, whatever the resistance
    assert_eq!(after(0, 1000.0), 1);
    assert_eq!(after(1, 1000.0), 1);
    // a stage over those the relays have goes down
    assert_eq!(after(2, 1000.0), 1);
    // without a current worth the name they hold what they have
    assert_eq!((after(0, 49.0), after(2, 49.0)), (0, 2));
    // the drop-out over the pick-up: the stage would go up and down every delay
    config.pick_up = [0.2116, 0.2509];
    config.drop_out = [0.098, 0.3];
    assert_eq!(relayed_stages(&config), 1);
}

/// A diesel-electric with 15 positions and rows of (up, down) for the relays of a type.
fn locomotive(kind: i32, rows: &[(f64, f64)], change: impl FnOnce(&mut FizDef)) -> Bench {
    Bench::new(|fiz| {
        fiz.engine.kind = EngineKind::DieselElectric;
        fiz.wheels.powered_axles = 4;
        fiz.control.main_positions = 15;
        fiz.control.second_positions = 3;
        fiz.diesel_electric.relay_type = kind;
        let row = |&(up, down): &(f64, f64)| ShuntRelay { up, down };
        fiz.series.shunt_relays = rows.iter().map(row).collect();
        change(fiz);
    })
}

/// The stage after a step of the relays, by the position of the controller, the stage before, the speed \[km/h\] and the
/// current \[A\].
fn stage(bench: &mut Bench, main: i32, before: i32, speed: f64, current: f64) -> i32 {
    let state = bench.state_mut();
    state.controllers.main = main;
    state.controllers.second = before;
    state.body.speed = speed;
    state.traction.motor_current = current;
    bench.turn(|turn| shunt_field_relays_check(turn, speed / 3.6, 0.5, 1000.0, 0.01));
    bench.state().controllers.second
}

#[test]
fn type_0_goes_by_the_current_against_the_share_of_the_power() {
    // at half the power the thresholds are half of these
    let mut bench = locomotive(
        0,
        &[(600.0, 0.0), (400.0, 1000.0), (200.0, 900.0), (0.0, 800.0)],
        |_| {},
    );
    assert_eq!(stage(&mut bench, 8, 0, 40.0, 301.0), 0);
    assert!(bench.happened().is_empty());
    assert_eq!(stage(&mut bench, 8, 0, 40.0, 300.0), 1);
    let sounds = bench.happened();
    for sound in [VehicleSound::Relay, VehicleSound::ShuntField] {
        assert!(
            sounds.contains(&Event::Sound { sound, loud: false }),
            "{sounds:?}"
        );
    }
    assert_eq!(stage(&mut bench, 8, 1, 40.0, 499.0), 1);
    assert_eq!(stage(&mut bench, 8, 1, 40.0, 500.0), 0);
    assert_eq!(stage(&mut bench, 8, 3, 40.0, 10.0), 3);
}

#[test]
fn type_1_goes_by_the_speed_unless_the_newer_relays_are_there() {
    let rows = [(30.0, 0.0), (45.0, 25.0), (60.0, 40.0), (0.0, 55.0)];
    let mut bench = locomotive(1, &rows, |_| {});
    for (before, speed, after) in [
        (0, 30.0, 0),
        (0, 30.1, 1),
        (1, 25.0, 1),
        (1, 24.9, 0),
        (2, 60.1, 3),
        (3, 54.0, 2),
    ] {
        assert_eq!(
            stage(&mut bench, 8, before, speed, 0.0),
            after,
            "{before} at {speed} km/h"
        );
    }
    // with the relay of the current of type 3 the motors of over 272.5 A keep the full field, and a stage takes its 3 s
    let mut bench = locomotive(1, &rows, |fiz| fiz.diesel_electric.current_relay = book());
    assert_eq!(stage(&mut bench, 8, 0, 40.0, 4.0 * 280.0), 0);
    assert!(bench.state().traction.shunt_current_relay.blocked);
    assert_eq!(stage(&mut bench, 8, 0, 40.0, 4.0 * 100.0), 0);
    assert_eq!(bench.state().traction.shunt_current_relay.pending, 1);
    // those of the resistance go before both
    let mut bench = locomotive(1, &rows, |fiz| {
        fiz.diesel_electric.current_relay = book();
        fiz.diesel_electric.resistance_relay = Some(fiz::ShuntResistanceRelay {
            delay: 0.0,
            ..resistance_relays()
        });
    });
    bench.state_mut().traction.engine_voltage = 520.0;
    assert_eq!(stage(&mut bench, 8, 0, 0.0, 2450.0), 1);
}

#[test]
fn type_2_goes_up_with_power_to_spare_and_down_by_the_current() {
    let mut bench = locomotive(2, &[(30.0, 0.0), (45.0, 700.0), (60.0, 600.0)], |_| {});
    bench.state_mut().traction.engine_power = 990.0;
    assert_eq!(stage(&mut bench, 8, 0, 35.0, 500.0), 0);
    bench.state_mut().traction.engine_power = 989.0;
    assert_eq!(stage(&mut bench, 8, 0, 35.0, 500.0), 1);
    assert_eq!(stage(&mut bench, 8, 1, 35.0, 700.0), 1);
    assert_eq!(stage(&mut bench, 8, 1, 35.0, 701.0), 0);
}

#[test]
fn types_3_and_4_do_nothing_without_their_relays() {
    for kind in [3, 4, 5] {
        let mut bench = locomotive(kind, &[(10.0, 0.0); 3], |_| {});
        bench.state_mut().traction.engine_voltage = 900.0;
        for before in [0, 2] {
            assert_eq!(stage(&mut bench, 15, before, 90.0, 100.0), before, "type {kind}");
        }
    }
    let mut bench = locomotive(3, &[(10.0, 0.0); 3], |fiz| {
        fiz.diesel_electric.current_relay.block = 272.5
    });
    assert_eq!(stage(&mut bench, 15, 0, 90.0, 100.0), 1);
}

#[test]
fn type_41_goes_up_at_full_power_only_and_slows_the_engine() {
    let mut bench = locomotive(41, &[(30.0, 0.0), (45.0, 700.0)], |_| {});
    bench.state_mut().traction.revolutions = 10.0;
    assert_eq!(stage(&mut bench, 14, 0, 40.0, 100.0), 0);
    assert_eq!(bench.state().traction.revolutions, 10.0);
    assert_eq!(stage(&mut bench, 15, 0, 40.0, 100.0), 1);
    assert_eq!(bench.state().traction.revolutions, 7.3);
    assert_eq!(stage(&mut bench, 15, 1, 40.0, 701.0), 0);
}

#[test]
fn type_45_goes_by_the_current_and_the_speed_from_position_11() {
    // up under 500, 450, 400 A; down over 900 A from the first stage, under 40 and 60 km/h from the others
    let rows = [(500.0, 900.0), (450.0, 40.0), (400.0, 60.0), (0.0, 60.0)];
    let mut bench = locomotive(45, &rows, |_| {});
    for (main, before, speed, current, after) in [
        (10, 0, 50.0, 100.0, 0),
        (11, 0, 50.0, 499.0, 1),
        (11, 0, 50.0, 500.0, 0),
        // up by the current, and down again at once: too slow for the second stage
        (11, 1, 39.0, 440.0, 1),
        (11, 1, 41.0, 440.0, 2),
        (11, 3, 50.0, 100.0, 3),
        // under the 11th position two stages at the most
        (10, 3, 70.0, 100.0, 2),
        (10, 2, 59.0, 100.0, 1),
        (10, 1, 10.0, 900.0, 1),
        (10, 1, 10.0, 901.0, 0),
        (8, 2, 70.0, 100.0, 2),
        (7, 2, 70.0, 100.0, 0),
    ] {
        let found = stage(&mut bench, main, before, speed, current);
        assert_eq!(
            found, after,
            "position {main}, stage {before}, {speed} km/h, {current} A"
        );
    }
}

#[test]
fn type_46_goes_by_the_current_and_the_speed_from_position_12() {
    let rows = [
        (500.0, 0.0),
        (45.0, 30.0),
        (400.0, 800.0),
        (0.0, 35.0),
        (0.0, 700.0),
    ];
    let mut bench = locomotive(46, &rows, |fiz| fiz.control.second_positions = 4);
    for (main, before, speed, current, after) in [
        (11, 0, 50.0, 100.0, 0),
        (12, 0, 50.0, 499.0, 1),
        // the odd stages by the current of the row before them and by their own speed
        (12, 1, 45.0, 499.0, 1),
        (12, 1, 46.0, 499.0, 2),
        (12, 1, 46.0, 500.0, 1),
        (12, 2, 46.0, 399.0, 3),
        // over 50 km/h what is on stays, but for the limit of the position
        (11, 2, 50.0, 900.0, 2),
        (11, 2, 49.0, 800.0, 2),
        (11, 2, 49.0, 801.0, 1),
        (11, 1, 29.0, 801.0, 0),
        (11, 1, 30.0, 801.0, 1),
        (11, 1, 29.0, 800.0, 1),
        (11, 3, 34.0, 701.0, 2),
        (10, 3, 60.0, 100.0, 2),
        (7, 1, 60.0, 100.0, 0),
    ] {
        let found = stage(&mut bench, main, before, speed, current);
        assert_eq!(
            found, after,
            "position {main}, stage {before}, {speed} km/h, {current} A"
        );
    }
}
