// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st44.cpp
//! The ST44 (M62) of its book (E. Domański, Z. Ożóg, "Lokomotywy spalinowe serii ST44", WKiŁ 1984): the excitation by the
//! amplistat with long steps, its relays of the field shunting and of the slip. What it does with its engine is with the
//! tests of the diesels.

use std::sync::Arc;

use super::train::Train;
use super::{approx, goes_on_alike};
use crate::commands::VehicleCommand as C;
use crate::controllers::originals::Original;
use crate::definition::VehicleDefinition;
use crate::fleet::FrameTime;
use crate::traction::circuits::CircuitState;
use crate::traction::circuits::testing::{proposed, proposed_changed};

const FOLDER: &str = "st44_v2";
const FILE: &str = "st44.fiz.inc";

/// Started up at a speed \[km/h\], the brakes released, forward.
fn going(definition: &Arc<VehicleDefinition>, speed: f64) -> Train {
    let mut train = Train::new(&[Arc::clone(definition)], speed);
    train.start_up();
    train.get_going();
    train
}

/// The controller up a notch a second to a position, the speed held.
fn notch_to(train: &mut Train, position: i32, speed: f64) {
    for _ in 0..60 {
        if train.power_position() >= position {
            break;
        }
        train.notch_up();
        train.hold(speed, 1.0);
    }
    assert_eq!(train.power_position(), position);
}

fn stage(train: &Train) -> i32 {
    train.engine().controllers.second
}

fn current(train: &Train) -> f64 {
    train.engine().traction.motor_current
}

#[test]
#[ignore = "needs the C++ sources"]
fn relays_of_the_resistance_without_their_values_leave_the_field_full() {
    // the ST44 of the game as it is, without the keys of the new physics
    let Some(game) = Original::fiz("st44_v2/m62-1151") else {
        return;
    };
    let definition = game.set("Engine", "RelayType", "4").definition();
    assert!(definition.fiz.diesel_electric.resistance_relay.is_none());
    let mut train = going(&definition, 40.0);
    notch_to(&mut train, 15, 60.0);
    train.hold(60.0, 10.0);
    assert!(current(&train) > 500.0);
    assert_eq!(stage(&train), 0);
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_position_15_with_the_field_shunted_a_copy_of_the_state_runs_on_alike() {
    let Some(definition) = proposed(FOLDER, FILE) else {
        return;
    };
    let mut first = going(&definition, 45.0);
    notch_to(&mut first, 15, 45.0);
    first.hold(45.0, 20.0);
    assert!(stage(&first) >= 1);
    goes_on_alike(&mut first, &definition, 45.0);
}

/// From position 8 straight to 15 at 20 km/h with steps of a length: the current at the end, its greatest and the range it
/// moves in over the last 10 s.
fn position_change(definition: &Arc<VehicleDefinition>, step: f64) -> (f64, f64, f64) {
    let mut train = going(definition, 20.0);
    notch_to(&mut train, 8, 20.0);
    train.hold(20.0, 30.0);
    train.command(C::IncMainCtrl { speed: 7 });
    assert_eq!(train.power_position(), 15);
    let steps = (40.0 / step).round() as u32;
    let a_second = (1.0 / step).round() as u32;
    let (mut greatest, mut least, mut most) = (0.0, f64::MAX, 0.0);
    for at in 0..steps {
        if at % a_second == 0 {
            train.attend();
        }
        train.set_speed(20.0);
        train.rig.step(FrameTime { dt: step, steps: 1 });
        greatest = f64::max(greatest, current(&train));
        if at >= steps - 10 * a_second {
            least = f64::min(least, current(&train));
            most = f64::max(most, current(&train));
        }
    }
    (current(&train), greatest, most - least)
}

#[test]
#[ignore = "needs the C++ sources"]
fn with_long_steps_the_excitation_settles_as_with_short_ones() {
    let Some(definition) = proposed(FOLDER, FILE) else {
        return;
    };
    let (current, greatest, range) = position_change(&definition, 0.01);
    for step in [0.05, 0.1] {
        let run = position_change(&definition, step);
        approx(run.0, current, 0.01);
        assert!(
            run.1 <= 1.02 * greatest,
            "{} of {greatest} A with {step} s",
            run.1
        );
        assert!(
            run.2 <= range + 0.002 * current,
            "{} of {range} A with {step} s",
            run.2
        );
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn a_second_stage_which_drops_out_over_its_pick_up_never_comes() {
    let change = [("ShuntResistanceOff=0.098|0.1067", "ShuntResistanceOff=0.098|0.3")];
    let Some(definition) = proposed_changed(FOLDER, FILE, &change) else {
        return;
    };
    let mut train = going(&definition, 20.0);
    notch_to(&mut train, 15, 20.0);
    let mut most = 0;
    for speed in 20..=90 {
        train.hold(f64::from(speed), 1.0);
        most = most.max(stage(&train));
    }
    assert_eq!(most, 1);
}

/// The changes of the stage up and down while the speed goes from one to the other, half a km/h a second.
fn shunting_through(train: &mut Train, from: f64, to: f64) -> (i32, i32) {
    let rate = if to > from { 0.5 } else { -0.5 };
    let (mut up, mut down) = (0, 0);
    let mut before = stage(train);
    for second in 0..=((to - from) / rate).round() as u32 {
        train.hold_with(from + rate * f64::from(second), 1.0, |train| {
            let now = stage(train);
            up += i32::from(now > before);
            down += i32::from(now < before);
            before = now;
        });
    }
    (up, down)
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_field_shunting_goes_up_and_down_once_a_stage_on_every_position() {
    let Some(definition) = proposed(FOLDER, FILE) else {
        return;
    };
    std::thread::scope(|scope| {
        for position in [15, 12, 9] {
            let definition = &definition;
            scope.spawn(move || {
                let mut train = going(definition, 20.0);
                notch_to(&mut train, position, 20.0);
                train.hold(20.0, 10.0);
                assert_eq!(stage(&train), 0);
                let up = shunting_through(&mut train, 20.0, 90.0);
                let top = stage(&train);
                assert_eq!(up, (top, 0), "position {position}");
                let down = shunting_through(&mut train, 90.0, 15.0);
                assert_eq!((down, stage(&train)), ((0, top), 0), "position {position}");
                assert!(top > 0 || position < 15);
            });
        }
    });
}

/// The conditions of the measurements of the book: a hot engine with the fan of its radiators at its full, the compressor cut
/// out, the windings at 110 degrees.
fn book_conditions(train: &mut Train) {
    let volume = train.definition().fiz.air.main_reservoir_volume;
    let state = train.engine_mut();
    if let Some(cooling) = &mut state.diesel.cooling {
        (cooling.engine_water, cooling.oil, cooling.oil_water) = (86.0, 69.0, 60.0);
    }
    if let Some(CircuitState::Selective(circuit)) = &mut state.traction.circuit {
        circuit.motors.temperatures.fill(110.0);
        circuit.motors.generator_temperature = 110.0;
    }
    let air = &mut state.air.supply.compressed_volume;
    *air = air.max(8.6 * volume);
}

fn is_slipping(train: &Train) -> bool {
    match &train.engine().traction.circuit {
        Some(CircuitState::Selective(circuit)) => circuit.motors.slipping,
        other => panic!("{other:?}"),
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn at_the_limit_of_adhesion_the_slip_relays_come_and_go_no_faster_than_the_circuit_settles() {
    let Some(definition) = proposed(FOLDER, FILE) else {
        return;
    };
    let mut train = going(&definition, 8.0);
    // under about 12 km/h on position 15 the wheelsets slip at the limit of adhesion (fig. 1-2)
    book_conditions(&mut train);
    notch_to(&mut train, 15, 8.0);
    let (mut picks, mut changes, mut slipping) = (0, 0, false);
    let (mut shortest, mut since) = (f64::MAX, 0.0);
    for _ in 0..30 {
        train.hold_with(8.0, 1.0, |train| {
            since += 0.01;
            let now = is_slipping(train);
            if now != slipping {
                // the first of them began before the measurement
                if changes > 0 {
                    shortest = f64::min(shortest, since);
                }
                changes += 1;
                since = 0.0;
                picks += i32::from(now);
            }
            slipping = now;
        });
        book_conditions(&mut train);
    }
    println!("{picks} times, each state {shortest:.2} s at the least");
    // the model: 51 times, each state 0.22 s at the least; the book gives no rate
    assert!((1..=60).contains(&picks), "{picks}");
    assert!(shortest >= 0.1, "{shortest}");
}
