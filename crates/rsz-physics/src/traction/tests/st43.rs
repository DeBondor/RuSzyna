// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st43.cpp
//! The ST43 the original proposes, against the book (J. Gronowicz, H. Obremski, "Lokomotywy spalinowe serii ST43") and the
//! model made of it.

use rsz_brakes::HandlePosition;

use super::train::Train;
use super::{approx, goes_on_alike, groups};
use crate::commands::VehicleCommand as C;
use crate::state::VehicleState;
use crate::traction::circuits::testing::{proposed, proposed_changed};
use crate::traction::circuits::{CircuitState, CircuitView, compound::CompoundState};
use crate::traction::fuse_off;
use crate::traction::gauges::show_current;
use rsz_vehicle_def::fiz;

const KILOGRAM_FORCE: f64 = 9.80665;

fn locomotive() -> Option<Train> {
    let mut train = Train::alone(&proposed("st43_v1", "st43")?);
    train.make_ready();
    Some(train)
}

fn circuit(state: &VehicleState) -> &CompoundState {
    match &state.traction.circuit {
        Some(CircuitState::Compound(circuit)) => circuit,
        other => panic!("{other:?}"),
    }
}

/// The contact of the field regulator.
fn contact(train: &Train) -> f64 {
    let Some(fiz::Circuit::Compound(config)) = &train.definition().fiz.diesel_electric.circuit else {
        panic!("the circuit of the ST43");
    };
    circuit(train.engine()).contact(config)
}

fn stage(train: &Train) -> i32 {
    circuit(train.engine()).weakening.stage
}

fn is_idle_forced(train: &Train) -> bool {
    circuit(train.engine()).shared.idle_causes.any()
}

fn ammeter(train: &mut Train, number: i32) -> f64 {
    train.turn(|turn| show_current(turn, number))
}

#[test]
#[ignore = "needs the C++ sources"]
fn started_the_engine_idles_at_350_rpm_and_the_generator_gives_nothing() {
    let Some(definition) = proposed("st43_v1", "st43") else {
        return;
    };
    let mut train = Train::alone(&definition);
    train.start_up();
    train.wait(20);
    approx(train.rpm(), 350.0, 0.01);
    approx(groups(train.engine()).last.current, 0.0, 1e-5);
    approx(train.force(), 0.0, 1e-5);
    approx(contact(&train), 40.0, 1e-5);
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_the_last_position_the_tractive_effort_is_that_of_the_book() {
    // fig. 1-10: the speed [km/h] and the force [kG], tyres half worn, the full fuel
    let book = [
        (15.0, 25200.0),
        (20.0, 21058.0),
        (30.0, 15104.0),
        (40.0, 11143.0),
        (60.0, 7520.0),
        (80.0, 5692.0),
        (100.0, 4615.0),
    ];
    for (speed, wanted) in book {
        let Some(mut train) = locomotive() else { return };
        train.notch_up_held(24, speed);
        assert!(train.is_max_power());
        train.hold(speed, 25.0);
        let force = train.mean_held(speed, 5.0, |state| state.traction.force) / KILOGRAM_FORCE;
        let last = groups(train.engine()).last.clone();
        assert!(!is_idle_forced(&train));
        approx(force, wanted, 0.09);
        // the generator gives about 1350 kW at its terminals (p. 109), the engine holds its 750 rpm
        approx(0.001 * last.voltage * last.current, 1350.0, 0.05);
        approx(train.rpm(), 750.0, 0.02);
        // the voltmeter and the ammeters show the generator and each group of motors, as on the desk
        approx(train.engine().traction.engine_voltage, last.voltage, 1e-5);
        let shown = [1, 2, 3].map(|number| ammeter(&mut train, number));
        approx(shown.iter().sum(), last.current, 0.01);
        approx(shown[0], last.current / 3.0, 0.02);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn each_position_holds_the_power_of_the_engine_the_book_gives_it() {
    // fig. 2-34: the position, the revolutions [1/min] and the power of the engine [KM]
    let book = [
        (6, 385.0, 465.0),
        (10, 452.0, 833.0),
        (14, 527.0, 1122.0),
        (18, 612.0, 1487.0),
        (22, 698.0, 1914.0),
        (24, 750.0, 2100.0),
    ];
    for (position, rpm, power) in book {
        let Some(mut train) = locomotive() else { return };
        train.notch_up_held(position, 40.0);
        train.hold(40.0, 60.0);
        let shaft = train.mean_held(40.0, 5.0, |state| state.diesel.governor.shaft_power) / 0.735_498_75;
        approx(train.rpm(), rpm, 0.02);
        approx(shaft, power, 0.04);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_starting_positions_keep_the_engine_idling_and_the_regulator_at_the_least_excitation() {
    let Some(mut train) = locomotive() else { return };
    // the force standing, read off fig. 1-10 [kG]
    for (position, wanted) in [(1, 2000.0), (2, 7000.0), (3, 11200.0)] {
        train.notch_up_held(position, 0.5);
        train.hold(0.5, 12.0);
        approx(train.force() / KILOGRAM_FORCE, wanted, 0.08);
        approx(train.rpm(), 350.0, 0.03);
        approx(contact(&train), 40.0, 1e-5);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_stages_come_in_as_the_regulator_runs_out_of_excitation_and_go_out_by_the_current() {
    let Some(mut train) = locomotive() else { return };
    train.notch_up_held(24, 30.0);
    train.hold(30.0, 20.0);
    assert_eq!(stage(&train), 0);
    // the speed rising half a km/h a second
    let (mut came_in, mut last) = ([0.0; 4], 0);
    for step in 0..140 {
        let speed = 30.0 + 0.5 * f64::from(step);
        train.hold(speed, 1.0);
        if stage(&train) > last {
            last = stage(&train);
            came_in[last as usize] = speed;
        }
    }
    assert_eq!(last, 3);
    assert_eq!(train.engine().controllers.second, 3);
    // the model: 46, 56 and 70 km/h with the separate winding warm
    approx(came_in[1], 46.0, 0.05);
    approx(came_in[2], 56.0, 0.05);
    approx(came_in[3], 70.0, 0.05);
    // Slowed down under load the current of the generator reaches 2500 A and the relays take the stages out, each once: one
    // taken out isn't let in again while the current stays over the return current, so the contactors don't chatter where the
    // current is over 2500 A with the stage in and under it without.
    let mut changes = 0;
    let mut count = |train: &mut Train, speed: f64| {
        train.hold_with(speed, 1.0, |train| {
            changes += i32::from(stage(train) != last);
            last = stage(train);
        });
    };
    for step in 0..164 {
        count(&mut train, 100.0 - 0.5 * f64::from(step));
    }
    assert_eq!((last, changes), (0, 3));
    assert!(!is_idle_forced(&train));
    // and speeding up again through the same band each stage comes in once and stays
    changes = 0;
    let mut count = |train: &mut Train, speed: f64| {
        train.hold_with(speed, 1.0, |train| {
            changes += i32::from(stage(train) != last);
            last = stage(train);
        });
    };
    for step in 0..164 {
        count(&mut train, 18.0 + 0.5 * f64::from(step));
    }
    assert_eq!((last, changes), (3, 3));
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_overcurrent_relay_of_a_group_takes_the_engine_to_idling_until_the_controller_is_at_0() {
    let Some(mut train) = locomotive() else { return };
    // the controller thrown to the last position at walking pace
    let mut most = 0.0_f64;
    for _ in 0..60 {
        if is_idle_forced(&train) {
            break;
        }
        train.notch_up();
        train.hold_with(3.0, 0.5, |train| {
            most = most.max(groups(train.engine()).groups.greatest_current())
        });
    }
    assert!(is_idle_forced(&train));
    assert!(most > 1250.0, "{most}");
    assert!(train.engine().traction.fuse_blown);
    // the engine coasts down from its 750 rpm on its own friction, then the governor holds it idling
    train.hold(3.0, 40.0);
    approx(train.rpm(), 350.0, 0.03);
    assert!(groups(train.engine()).last.current.abs() < 50.0);
    assert!(!groups(train.engine()).excited);
    // back at 0 the relays drop out, and the positions give their force again
    while train.power_position() > 0 && train.notch_down() {}
    assert_eq!(train.power_position(), 0);
    train.hold(3.0, 2.0);
    assert!(!is_idle_forced(&train));
    assert!(!train.engine().traction.fuse_blown);
    train.notch_up_held(6, 3.0);
    train.hold(3.0, 10.0);
    assert!(train.force() > 50000.0, "{}", train.force());
}

#[test]
#[ignore = "needs the C++ sources"]
fn with_the_brake_pipe_emptied_the_emergency_contactor_takes_the_power_away() {
    let Some(mut train) = locomotive() else { return };
    train.notch_up_held(12, 40.0);
    train.hold(40.0, 20.0);
    assert!(train.force() > 20000.0, "{}", train.force());
    train.handle_to(HandlePosition::Emergency);
    train.hold(40.0, 20.0);
    assert!(train.engine().air.brake_pipe.pressure < 1.0);
    assert!(circuit(train.engine()).shared.idle_causes.pipe_pressure);
    approx(train.rpm(), 350.0, 0.03);
    assert!(train.force() < 2000.0, "{}", train.force());
}

#[test]
#[ignore = "needs the C++ sources"]
fn without_the_blowers_of_the_motors_the_engine_only_idles() {
    let Some(mut train) = locomotive() else { return };
    train.switch_blowers(false);
    train.hold(20.0, 5.0);
    assert!(!train.engine().traction.blowers[rsz_core::End::Front].active);
    train.notch_up_held(16, 20.0);
    train.hold(20.0, 15.0);
    let view = CircuitView::in_charge(train.definition(), train.engine()).expect("the circuit");
    assert!(view.is_engine_held_idling());
    approx(train.rpm(), 350.0, 0.03);
    assert!(train.force() < 5000.0, "{}", train.force());
}

#[test]
#[ignore = "needs the C++ sources"]
fn started_from_rest_alone_it_gets_away_and_reaches_its_top_speed() {
    let Some(mut train) = locomotive() else { return };
    // a position a second while the current of the groups stays under their relays
    let mut at_60 = 0;
    let mut time = 0;
    while time < 240 && train.engine().body.velocity * 3.6 < 98.0 {
        if train.power_position() < 24 && groups(train.engine()).groups.greatest_current() < 1100.0 {
            train.notch_up();
        }
        train.wait(1);
        time += 1;
        if at_60 == 0 && train.engine().body.velocity * 3.6 >= 60.0 {
            at_60 = time;
        }
    }
    assert!(!is_idle_forced(&train));
    assert!(at_60 > 0 && at_60 < 90, "{at_60}");
    assert!(train.engine().body.velocity * 3.6 >= 98.0);
    assert_eq!(stage(&train), 3);
}

#[test]
#[ignore = "needs the C++ sources"]
fn notched_to_1_coasting_fast_the_groups_take_their_current_from_the_generator() {
    let Some(mut train) = locomotive() else { return };
    train.hold(95.0, 5.0);
    train.notch_up();
    assert_eq!(train.power_position(), 1);
    let (mut least, mut most) = (0.0_f64, 0.0_f64);
    train.hold_with(95.0, 10.0, |train| {
        for current in &groups(train.engine()).groups.currents[..3] {
            least = least.min(*current);
            most = most.max(*current);
        }
    });
    assert!(least > -1.0, "{least}");
    // what the low voltage of the first position drives through the series motors at that speed
    assert!(most > 5.0 && most < 300.0, "{most}");
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_reverser_put_to_0_takes_the_load_off_the_engine_and_the_current_off_the_ammeters() {
    let Some(mut train) = locomotive() else { return };
    train.notch_up_held(24, 40.0);
    train.hold(40.0, 20.0);
    assert!(groups(train.engine()).shaft_power > 1.0e6);
    // the controller and the reverser thrown to 0 at once
    while train.notch_down() {}
    while train.engine().controllers.direction > 0 && train.command(C::DirectionBackward) {}
    assert_eq!(train.engine().controllers.direction, 0);
    train.hold(40.0, 20.0);
    approx(groups(train.engine()).last.current, 0.0, 1e-5);
    approx(ammeter(&mut train, 1), 0.0, 1e-5);
    approx(train.engine().traction.motor_current, 0.0, 1e-5);
    assert!(groups(train.engine()).shaft_power < 50.0e3);
    approx(train.rpm(), 350.0, 0.03);
    approx(train.force(), 0.0, 1e-5);
}

#[test]
#[ignore = "needs the C++ sources"]
fn a_fuse_blown_by_something_else_than_the_overcurrent_relays_stays_blown() {
    let Some(mut train) = locomotive() else { return };
    train.hold(0.0, 1.0);
    assert!(!train.engine().traction.fuse_blown);
    train.turn(|turn| fuse_off(turn));
    train.hold(0.0, 1.0);
    assert!(train.engine().traction.fuse_blown);
    assert!(!groups(train.engine()).groups.is_any_tripped());
    assert!(!is_idle_forced(&train));
}

#[test]
#[ignore = "needs the C++ sources"]
fn running_on_part_of_the_motors_the_disconnector_takes_a_group_out() {
    let changes = [(
        "EngineType=DieselElectric",
        "EngineType=DieselElectric PoweredAxlesEmergency=4",
    )];
    let Some(definition) = proposed_changed("st43_v1", "st43", &changes) else {
        return;
    };
    let mut train = Train::alone(&definition);
    train.make_ready();
    assert!(train.command(C::EmergencyMotorsSwitch { on: true }));
    assert_eq!(train.engine().controllers.disconnector.powered_axles, 4);
    train.notch_up_held(8, 20.0);
    train.hold(20.0, 20.0);
    let currents = groups(train.engine()).groups.currents;
    assert!(currents[0] > 300.0, "{currents:?}");
    approx(currents[1], currents[0], 0.05);
    approx(currents[2], 0.0, 1e-5);
    assert!(!groups(train.engine()).groups.is_any_tripped());
    assert!(train.force() > 50000.0, "{}", train.force());
}

#[test]
#[ignore = "needs the C++ sources"]
fn put_into_the_state_of_another_one_under_full_power_it_goes_on_as_that_one() {
    let Some(definition) = proposed("st43_v1", "st43") else {
        return;
    };
    let Some(mut train) = locomotive() else { return };
    train.notch_up_held(24, 40.0);
    train.hold(40.0, 30.0);
    goes_on_alike(&mut train, &definition, 40.0);
}
