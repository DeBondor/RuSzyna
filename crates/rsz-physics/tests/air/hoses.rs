// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brake_pipe.cpp, tests/unit/test_feed_pipe.cpp
//! The air which goes through the hoses along a train: in enough parts of a step for the pipes not to overshoot each other, and
//! in the order of the vehicles.

use std::sync::Arc;

use rsz_brakes::{BrakeDelays, BrakeStatus};
use rsz_core::End;
use rsz_physics::Settings;
use rsz_physics::air::hoses::pipe_couplers_substeps;
use rsz_physics::air::state::PipeKind;
use rsz_physics::air::{exchange_through_hoses, exchange_through_hoses_along};
use rsz_physics::rig::Rig;
use rsz_vehicle_def::fiz::Couplings;

use crate::train::{FULL_COUPLING, HOOK_AND_BRAKE_HOSE, Text, Train, assert_near, real};

const STEP: f64 = 0.01;

#[test]
fn a_vehicle_made_in_code_without_a_pipe_section_still_has_a_pipe() {
    let mut rig = Rig::new();
    let wagons = [(); 3].map(|()| rig.wagon("wagon"));
    assert_eq!(
        rig.vehicle_mut(wagons[0]).definition().fiz.brakes.pipe_section,
        0.0
    );
    rig.join_all(HOOK_AND_BRAKE_HOSE);
    rig.push(10.0);
    rig.run(1.0);
    for id in wagons {
        let state = rig.state(id);
        assert!((4.5..5.5).contains(&state.air.brake_pipe.pressure));
        // something which isn't a number doesn't equal itself
        assert_eq!(state.air, state.air.clone());
    }
}

fn freight_wagon() -> Text {
    Text::wagon()
        .set("Dimensions:", "L", 14.0)
        .set("Brake:", "BrakeValve", "ESt3")
        .set("Brake:", "Size", 16)
}

/// Wagons joined by the hook and the brake hose, with 5 bar in their pipes.
fn filled(count: usize) -> Train {
    let mut train = Train::new();
    for _ in 0..count {
        train.add(freight_wagon().read(), 0, HOOK_AND_BRAKE_HOSE, 0.0);
    }
    for index in 0..count {
        set_pipe(&mut train, index, 5.0);
    }
    train
}

fn set_pipe(train: &mut Train, index: usize, pressure: f64) {
    let pipe = &mut train.vehicle_mut(index).state.air.brake_pipe;
    pipe.reservoir.fill(pressure);
    pipe.reservoir.act();
    pipe.pressure = pressure;
    pipe.couplers_pending = true;
}

/// What is in the pipe of a vehicle with what has flown in since it was settled.
fn content(train: &Train, index: usize) -> f64 {
    train.air(index).brake_pipe.reservoir.pending_pressure()
}

#[test]
fn a_wave_goes_down_the_train_at_once_and_up_a_vehicle_a_part() {
    let mut train = filled(12);
    set_pipe(&mut train, 0, 4.0);
    let parts = train.turn(0, |turn| pipe_couplers_substeps(turn, PipeKind::Brake, STEP));
    assert!((2..=4).contains(&parts), "{parts}");
    train.turn(0, |turn| exchange_through_hoses(turn, STEP));
    // each vehicle already sees what the one before it has just got
    for index in 1..12 {
        assert!(content(&train, index) < 5.0, "{index}");
        assert!(content(&train, index) > content(&train, index - 1), "{index}");
    }

    // against the order of the vehicles it reaches one in each part
    let mut train = filled(12);
    set_pipe(&mut train, 11, 4.0);
    train.turn(0, |turn| exchange_through_hoses(turn, STEP));
    let reached = (0..11).filter(|&index| content(&train, index) < 5.0).count();
    assert_eq!(reached, parts as usize);
}

#[test]
fn no_air_is_lost_in_the_hoses() {
    let mut train = filled(6);
    set_pipe(&mut train, 2, 3.0);
    set_pipe(&mut train, 5, 0.0);
    let all = |train: &Train| -> f64 {
        (0..6)
            .map(|index| {
                let pipe = &train.air(index).brake_pipe.reservoir;
                pipe.volume() + pipe.pending()
            })
            .sum()
    };
    let before = all(&train);
    for _ in 0..200 {
        for index in 0..6 {
            train.vehicle_mut(index).state.air.brake_pipe.couplers_pending = true;
        }
        train.turn(0, |turn| exchange_through_hoses(turn, STEP));
    }
    assert!((all(&train) - before).abs() < 1e-9 * before);
    let ends = content(&train, 0) - content(&train, 5);
    assert!(ends.abs() < 1.0, "{ends}");
}

#[test]
fn along_a_list_the_order_is_that_of_the_list() {
    let exchanged = |along: Option<[usize; 5]>| {
        let mut train = filled(5);
        set_pipe(&mut train, 4, 4.0);
        let line = along.map(|line| line.map(|index| train.ids[index]));
        train.turn(0, |turn| match line {
            Some(line) => exchange_through_hoses_along(turn, &line, STEP),
            None => exchange_through_hoses(turn, STEP),
        });
        [0, 1, 2, 3, 4].map(|index| content(&train, index))
    };
    let usual = exchanged(None);
    assert_eq!(usual, exchanged(Some([0, 1, 2, 3, 4])));
    let backwards = exchanged(Some([4, 3, 2, 1, 0]));
    assert_ne!(usual, backwards);
    // from the end the low pressure is at, the wave goes through the whole train at once
    assert!(backwards[0] < 5.0);
}

#[test]
fn a_vehicle_at_rest_takes_air_and_passes_none_on() {
    // the middle one hasn't stepped its pipe: the trains on both sides of it end there
    let mut train = filled(3);
    set_pipe(&mut train, 2, 3.5);
    let exchange = |train: &mut Train| {
        for index in [0, 2] {
            train.vehicle_mut(index).state.air.brake_pipe.couplers_pending = true;
        }
        train.vehicle_mut(1).state.air.brake_pipe.couplers_pending = false;
        train.turn(0, |turn| exchange_through_hoses(turn, STEP));
    };
    exchange(&mut train);
    // what flows goes by the pressure of its last step, which it keeps
    assert_eq!(train.pipe(1), 5.0);
    assert_eq!(content(&train, 0), 5.0);
    assert!(content(&train, 1) < 5.0);
    for _ in 0..500 {
        exchange(&mut train);
    }
    assert!(content(&train, 2) > 3.6);
    assert_eq!(train.pipe(1), 5.0);
}

#[test]
fn a_hose_which_is_not_there_carries_nothing() {
    let mut train = Train::new();
    for _ in 0..2 {
        train.add(freight_wagon().read(), 0, Couplings::COUPLER, 0.0);
    }
    set_pipe(&mut train, 0, 5.0);
    set_pipe(&mut train, 1, 0.0);
    train.turn(0, |turn| exchange_through_hoses(turn, STEP));
    assert_eq!((content(&train, 0), content(&train, 1)), (5.0, 0.0));
    assert!(!train.air(0).brake_pipe.couplers_pending);
}

/// A train with wagons which rest and wake, and two of which are left behind.
#[test]
fn wagons_held_by_their_brakes_rest_and_wake_and_can_be_left_behind() {
    let mut train = Train::with(Settings {
        rest_when_held: true,
        ..Settings::default()
    });
    train.rig.shape.slope = 0.01;
    for _ in 0..6 {
        train.add(freight_wagon().read(), 0, HOOK_AND_BRAKE_HOSE, 0.0);
    }
    train.hold_pipe(0, 5.0);
    let (mut slept, mut woke) = (0, 0);
    let mut awake = [true; 6];
    let mut run = |train: &mut Train, seconds: f64| {
        for _ in 0..(seconds / STEP) as usize {
            train.step();
            for (index, before) in awake.iter_mut().enumerate() {
                let now = train.state(index).body.awake;
                slept += usize::from(*before && !now);
                woke += usize::from(!*before && now);
                *before = now;
            }
        }
    };
    run(&mut train, 60.0);
    train.hold_pipe(0, 3.5);
    run(&mut train, 30.0);
    assert!(train.detach(3, End::Rear));
    run(&mut train, 60.0);
    train.hold_pipe(0, 5.0);
    run(&mut train, 60.0);
    assert!(slept > 0 && woke > 0, "{slept} {woke}");
    // the hose hangs open at both ends of the gap for good, as in the original: only the front part is filled again
    assert!(train.pipe(3) > 4.5, "{}", train.pipe(3));
    assert!(train.pipe(4) < 4.0, "{}", train.pipe(4));
}

type Builder = fn() -> Option<Train>;

/// A locomotive and 37 empty two-axle freight wagons with ESt3, set to G, the pipe charged.
fn freight_train() -> Option<Train> {
    let (locomotive, wagon) = (real("st44_v2/m62-1151")?, real("3wl_v2/3wl")?);
    assert_near(wagon.fiz.brakes.pipe_section, 0.792, 1e-5);
    let mut train = Train::new();
    train.add(locomotive, 0, FULL_COUPLING, 0.0);
    for _ in 0..37 {
        let index = train.add(Arc::clone(&wagon), 0, FULL_COUPLING, 0.0);
        train.delay(index, BrakeDelays::G);
    }
    train.hold_pipe(0, 5.0);
    Some(train)
}

/// A locomotive and so many passenger cars with ESt4, set to R.
fn passenger_train(locomotive: &str) -> Option<Train> {
    let (locomotive, car) = (real(locomotive)?, real("11xa_v2/93a")?);
    assert_near(car.fiz.brakes.pipe_section, 0.507, 1e-5);
    let mut train = Train::new();
    train.add(locomotive, 0, FULL_COUPLING, 0.0);
    for _ in 0..10 {
        train.add(Arc::clone(&car), 0, FULL_COUPLING, 0.0);
    }
    train.hold_pipe(0, 5.0);
    Some(train)
}

/// How long until the pipe of the last vehicle is 0.5 bar down, once the locomotive holds its own at a pressure \[s\], with
/// steps of a length.
fn application_time(build: impl Fn() -> Option<Train>, pressure: f64, step: f64) -> Option<f64> {
    let mut train = build()?;
    train.dt = step;
    train.run(60.0);
    let last = train.ids.len() - 1;
    let start = train.pipe(last);
    train.hold_pipe(0, pressure);
    let mut time = 0.0;
    while train.pipe(last) > start - 0.5 && time < 60.0 {
        train.step();
        time += step;
    }
    Some(time)
}

/// Every distributor sees the pressure of its pipe, and no vehicle brakes.
fn assert_released(train: &Train) {
    for index in 1..train.ids.len() {
        let distributor = train.brakes(index).distributor.base();
        let seen = distributor.chamber_pressure() - train.pipe(index);
        assert!(seen.abs() < 0.005, "{index}: {seen}");
        assert!(!distributor.status.contains(BrakeStatus::APPLY), "{index}");
        assert!(!distributor.status.contains(BrakeStatus::HOLD), "{index}");
        assert!(train.cylinder(index) < 0.1, "{index}: {}", train.cylinder(index));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_distributors_of_a_standing_freight_train_see_the_pressure_of_the_pipe() {
    let Some(mut train) = freight_train() else { return };
    train.run(300.0);
    assert_released(&train);
    for index in 1..train.ids.len() {
        assert!(train.pipe(index) > 4.9, "{index}: {}", train.pipe(index));
    }
    let parts = train.turn(1, |turn| pipe_couplers_substeps(turn, PipeKind::Brake, STEP));
    assert_eq!(parts, 3);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_brake_application_reaches_the_end_of_a_freight_train_as_with_short_steps() {
    for pressure in [4.0, 3.5] {
        let Some(short) = application_time(freight_train, pressure, 0.001) else {
            return;
        };
        let usual = application_time(freight_train, pressure, STEP).unwrap();
        println!("to {pressure} bar: {short} s, in the usual steps {usual} s");
        assert!(short < 60.0);
        assert_near(usual, short, 0.1);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_passenger_train_brakes_as_with_short_steps() {
    let build = || passenger_train("st44_v2/m62-1151");
    let Some(mut train) = build() else { return };
    train.run(300.0);
    assert_released(&train);
    let short = application_time(build, 3.5, 0.001).unwrap();
    let usual = application_time(build, 3.5, STEP).unwrap();
    println!("{short} s, in the usual steps {usual} s");
    assert_near(usual, short, 0.05);
}

/// Three EN57 units, driven from the front cab.
fn units() -> Option<Train> {
    let mut train = Train::new();
    for index in 0..9 {
        let path = if index % 3 == 1 {
            "en57_v1/6ba_840"
        } else {
            "en57_v1/5bgb"
        };
        let definition = real(path)?;
        train.add(definition, i32::from(index == 0), FULL_COUPLING, 0.0);
    }
    Some(train)
}

/// Three SM40 shunters, driven from the first.
fn shunters() -> Option<Train> {
    let mut train = Train::new();
    for index in 0..3 {
        train.add(real("sm40_v1/sm40")?, i32::from(index == 0), FULL_COUPLING, 0.0);
    }
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_main_pipes_of_units_stand_at_the_pressure_of_their_reservoirs() {
    let trains: [(Builder, f64); 2] = [(units, 7.0), (shunters, 7.5)];
    for (build, pressure) in trains {
        let Some(mut train) = build() else { return };
        for index in 0..train.ids.len() {
            train.hold_reservoir(index, pressure);
        }
        train.run(60.0);
        for _ in 0..100 {
            train.step();
            for index in 0..train.ids.len() {
                let off = train.air(index).main_pipe.pressure - pressure;
                assert!(off.abs() < 0.01, "{index}: {off}");
            }
        }
        if train.ids.len() == 9 {
            let parts = train.turn(1, |turn| pipe_couplers_substeps(turn, PipeKind::Main, STEP));
            assert_eq!(parts, 2);
        }
    }
}

/// Fills the main reservoir and its pipe of a vehicle at once.
fn fill_main(train: &mut Train, index: usize, pressure: f64) {
    let vehicle = train.vehicle_mut(index);
    let volume = vehicle.definition().fiz.air.main_reservoir_volume;
    let air = &mut vehicle.state.air;
    air.supply.compressed_volume = pressure * volume;
    air.supply.main_reservoir_pressure = pressure;
    air.main_pipe.reservoir.fill(pressure);
    air.main_pipe.reservoir.act();
    air.main_pipe.pressure = pressure;
}

/// How long until the main reservoirs of the ends of the units are within 0.05 bar, with the first one filled a bar over the
/// others \[s\], and the largest step of a pipe to and fro \[bar\].
fn evened_out(step: f64) -> Option<(f64, f64)> {
    let mut train = units()?;
    train.dt = step;
    for index in 0..9 {
        fill_main(&mut train, index, if index == 0 { 7.0 } else { 6.0 });
    }
    let pipes =
        |train: &Train| -> [f64; 9] { std::array::from_fn(|index| train.air(index).main_pipe.pressure) };
    let mut before = pipes(&train);
    let mut change = [0.0_f64; 9];
    let (mut time, mut zigzag) = (0.0, 0.0_f64);
    while time < 60.0 {
        train.step();
        time += step;
        let now = pipes(&train);
        for index in 0..9 {
            let step = now[index] - before[index];
            if step * change[index] < 0.0 {
                zigzag = zigzag.max(step.abs().min(change[index].abs()));
            }
            change[index] = step;
        }
        before = now;
        let reservoir = |index: usize| train.air(index).supply.main_reservoir_pressure;
        if (reservoir(0) - reservoir(8)).abs() < 0.05 {
            return Some((time, zigzag));
        }
    }
    Some((60.0, zigzag))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_main_reservoirs_of_a_unit_even_out_as_with_short_steps() {
    let Some(short) = evened_out(0.001) else { return };
    let usual = evened_out(STEP).unwrap();
    println!(
        "{} s, in the usual steps {} s, to and fro {} bar",
        short.0, usual.0, usual.1
    );
    assert!(short.0 < 60.0);
    assert_near(usual.0, short.0, 0.1);
    assert!(usual.1 < 0.05);
}

/// How long until the main pipe of the last car, emptied with all the others, is within 0.2 bar of the locomotive's \[s\].
fn charging_time(step: f64) -> Option<f64> {
    let mut train = passenger_train("ep09_v2/104e")?;
    train.dt = step;
    train.hold_reservoir(0, 9.0);
    for index in 1..11 {
        assert_eq!(
            train.vehicle(index).definition().fiz.air.main_reservoir_volume,
            0.0
        );
        fill_main(&mut train, index, 0.0);
    }
    let pipe = |train: &Train, index: usize| train.air(index).main_pipe.pressure;
    let mut time = 0.0;
    while time < 60.0 && (pipe(&train, 10) < 1.0 || (pipe(&train, 10) - pipe(&train, 0)).abs() > 0.2) {
        train.step();
        time += step;
    }
    Some(time)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_main_pipe_of_a_passenger_train_fills_as_with_short_steps() {
    let Some(short) = charging_time(0.001) else { return };
    let usual = charging_time(STEP).unwrap();
    println!("{short} s, in the usual steps {usual} s");
    assert!(short < 60.0);
    assert_near(usual, short, 0.05);
}
