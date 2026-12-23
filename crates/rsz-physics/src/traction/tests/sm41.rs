// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm41.cpp
//! The SM41 the original proposes, against its books (S. Bolewski, "Lokomotywy spalinowe serii SM40 i SM41", WKiŁ 1968: A;
//! "Obsługa i utrzymanie lokomotywy spalinowej serii SM41", COBiRTK 1966: B) and the model made of them.

use rsz_vehicle_def::fiz;

use super::train::Train;
use super::{approx, goes_on_alike, groups};
use crate::commands::VehicleCommand as C;
use crate::state::VehicleState;
use crate::traction::circuits::testing::{proposed, proposed_changed};
use crate::traction::circuits::{CircuitState, exciter::ExciterState};
use crate::traction::drive::line_contactors_position;
use crate::traction::gauges::show_current;

const KILOGRAM_FORCE: f64 = 9.80665;
/// The power of a metric horse \[kW\].
const HORSE: f64 = 0.735_498_75;

// the positions of the controller: 0, S, X, 1a-1d, 2-6, 7a-7i
const POSITION_S: i32 = 1;
const POSITION_X: i32 = 2;
const POSITION_1A: i32 = 3;
const POSITION_2: i32 = 7;
const POSITION_7A: i32 = 12;
const POSITION_7I: i32 = 20;

/// Ready, with its windings at a temperature \[deg C\] as after a run.
fn locomotive(temperature: f64) -> Option<Train> {
    let mut train = Train::alone(&proposed("sm41_v1", "sm41")?);
    train.make_ready();
    let Some(CircuitState::Exciter(circuit)) = &mut train.engine_mut().traction.circuit else {
        panic!("the circuit of the SM41");
    };
    circuit.shared.groups.temperatures = [temperature; 8];
    circuit.shared.groups.field_temperatures = [temperature; 8];
    circuit.generator.temperature = temperature;
    Some(train)
}

/// With the windings at the temperature of the air.
fn cold() -> Option<Train> {
    let mut train = Train::alone(&proposed("sm41_v1", "sm41")?);
    train.make_ready();
    Some(train)
}

fn circuit(state: &VehicleState) -> &ExciterState {
    match &state.traction.circuit {
        Some(CircuitState::Exciter(circuit)) => circuit,
        other => panic!("{other:?}"),
    }
}

fn is_shunted(train: &Train) -> bool {
    circuit(train.engine()).shunting.is_any_closed()
}

fn current(train: &Train) -> f64 {
    groups(train.engine()).last.current
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_s_the_engine_runs_up_without_the_contactors_and_on_x_they_close_without_excitation() {
    let Some(mut train) = cold() else { return };
    train.hold(0.0, 20.0);
    // the first range of the governor is 450-520 rpm, the idling of the book 470 (A p. 114; 440-510 in B)
    assert!((450.0..475.0).contains(&train.rpm()), "{}", train.rpm());
    approx(current(&train), 0.0, 1e-5);
    approx(train.force(), 0.0, 1e-5);
    let fuel = train.engine().diesel.engine.fuel_flow;
    assert!((5.0..30.0).contains(&fuel), "{fuel}");
    // S: the first step of the fill, about 900 rpm with no load (A p. 114), within the 3 % of the dead band of the governor
    train.notch_up_held(POSITION_S, 0.0);
    train.hold(0.0, 10.0);
    assert!((868.0..905.0).contains(&train.rpm()), "{}", train.rpm());
    assert!(!train.engine().traction.main.contactors.closed);
    // who drives goes on from S though the contactors are open: they close on X
    assert_eq!(
        line_contactors_position(train.definition(), train.engine()),
        POSITION_X
    );
    approx(current(&train), 0.0, 1e-5);
    // X: the line contactors closed, no excitation: the residual field alone
    train.notch_up_held(POSITION_X, 0.0);
    train.hold(0.0, 5.0);
    assert!(train.engine().traction.main.contactors.closed);
    assert!(!groups(train.engine()).excited);
    assert!(current(&train) < 400.0);
    // 1a: the excitation on its first tap; 529 A in the model with the motors at 90 degrees, a quarter more with them cold
    train.notch_up_held(POSITION_1A, 0.0);
    train.hold(0.0, 10.0);
    assert!(groups(train.engine()).excited);
    assert!((520.0..700.0).contains(&current(&train)), "{}", current(&train));
    // back at 0 the contactors open and the engine idles
    while train.power_position() > 0 {
        train.notch_down();
    }
    train.hold(0.0, 10.0);
    assert!(!train.engine().traction.main.contactors.closed);
    assert!(train.rpm() < 480.0, "{}", train.rpm());
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_7i_the_tractive_effort_is_that_of_the_curves_of_the_books() {
    // the speed [km/h], the force at the rims by the model, by Ganz (A fig. 7) and on the hook as COBiRTK measured it (B p. 21)
    // [kN]
    let book = [
        (4.0, 174.1, 182.4, 152.5),
        (8.0, 127.9, 120.8, 113.2),
        (12.0, 95.3, 94.9, 87.3),
        (20.0, 62.0, 57.7, 59.4),
        (40.0, 31.0, 28.8, 27.3),
        (60.0, 21.2, 18.2, 15.6),
        (80.0, 15.9, 12.8, 8.6),
    ];
    for (speed, model, rims, hook) in book {
        let Some(mut train) = locomotive(90.0) else { return };
        train.notch_up_held(POSITION_7I, speed);
        assert!(train.is_max_power());
        train.hold(speed, 40.0);
        let force = 0.001 * train.mean_held(speed, 5.0, |state| state.traction.force);
        let shared = groups(train.engine()).clone();
        assert!(!shared.idle_causes.any());
        approx(force, model, 0.05);
        // the hook has the resistance of the locomotive less than the rims, and Ganz drew its curve on the safe side
        assert!(force > hook && force < 1.3 * rims, "{speed} km/h: {force} kN");
        // the field is shunted over 31-34 km/h
        assert_eq!(is_shunted(&train), speed > 35.0);
        assert_eq!(train.engine().controllers.second, i32::from(speed > 35.0));
        // the voltmeter and the ammeters show the generator and each group of motors
        approx(train.engine().traction.engine_voltage, shared.last.voltage, 1e-5);
        let shown = train.turn(|turn| [0, 1, 2].map(|number| show_current(turn, number)));
        approx(shown[0], shared.last.current, 1e-5);
        approx(shown[1] + shown[2], shared.last.current, 0.01);
        if (8.0..=60.0).contains(&speed) {
            // the regulator of the exciter holds the 1100 rpm of the position, the generator gives 345-375 kW
            approx(train.rpm(), 1100.0, 0.01);
            let power = 0.001 * shared.last.voltage * shared.last.current;
            assert!((340.0..395.0).contains(&power), "{speed} km/h: {power} kW");
        }
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn each_step_of_the_fill_holds_its_revolutions_and_its_power() {
    // the position, the revolutions under load and the power of the generator [kW] the dynamometer tests give, table 9 (A)
    let book = [
        (POSITION_2, 845.0, 175.0, 192.0),
        (8, 890.0, 223.0, 238.0),
        (9, 930.0, 264.0, 283.0),
        (10, 970.0, 306.0, 326.0),
        (11, 1005.0, 342.0, 365.0),
        (POSITION_7A, 1100.0, 402.0, 412.0),
    ];
    for (position, rpm, least, most) in book {
        let Some(mut train) = locomotive(90.0) else { return };
        train.notch_up_held(position, 10.0);
        train.hold(10.0, 40.0);
        let mean = train.mean_held(10.0, 5.0, |state| 60.0 * state.traction.revolutions);
        approx(mean, rpm, 0.012);
        // on the locomotive the engine drives its fans, the lighting generator and the compressor too, which those tests had
        // off: 30 to 45 kW less for the generator than there
        let last = &groups(train.engine()).last;
        let power = 0.001 * last.voltage * last.current;
        assert!(
            power > least - 48.0 && power < most - 20.0,
            "position {position}: {power} kW"
        );
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn with_the_motors_standing_the_generator_gives_2000_to_2200_a() {
    // the test of the book (A p. 183) is that of a locomotive warmed up
    let Some(mut train) = locomotive(60.0) else { return };
    train.notch_up_held(POSITION_7I, 0.0);
    train.hold(0.0, 20.0);
    assert!((2000.0..2200.0).contains(&current(&train)), "{}", current(&train));
    // the overcurrent relays of the groups hold
    assert!(!groups(train.engine()).groups.is_any_tripped());
    assert!(!groups(train.engine()).idle_causes.any());
    // near the 18 600 kG the books take for the limit of adhesion
    let force = train.force() / KILOGRAM_FORCE;
    assert!((17500.0..20500.0).contains(&force), "{force}");
    assert!(!is_shunted(&train));
}

#[test]
#[ignore = "needs the C++ sources"]
fn running_up_on_7i_the_field_is_shunted_once_with_the_engine_on_its_first_step_meanwhile() {
    let Some(mut train) = locomotive(90.0) else { return };
    train.notch_up_held(POSITION_7I, 15.0);
    train.hold(15.0, 20.0);
    let (mut least, mut shunted_at, mut last) = (2000.0_f64, Vec::new(), false);
    for step in 0..6500 {
        let speed = 15.0 + 0.01 * f64::from(step);
        train.hold(speed, 0.05);
        if is_shunted(&train) != last {
            last = is_shunted(&train);
            shunted_at.push(speed);
        }
        if circuit(train.engine()).shunting.is_valve_cut() {
            least = least.min(train.rpm());
        }
    }
    assert!(last);
    // the model: 31-34 km/h; the curves of the books show the step at 24-25 km/h
    let [at] = shunted_at[..] else {
        panic!("{shunted_at:?}")
    };
    assert!((28.0..36.0).contains(&at), "{at}");
    // the valve M cut: the engine slows towards the 800-900 rpm of its first step (A p. 116)
    assert!((780.0..1000.0).contains(&least), "{least}");
    assert!(train.rpm() > 1090.0, "{}", train.rpm());
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_overcurrent_relay_of_a_group_takes_the_excitation_off_until_the_controller_is_at_0() {
    // relays set lower than those of the locomotive, to trip them standing
    let changes = [("Overcurrent=1350", "Overcurrent=800")];
    let Some(definition) = proposed_changed("sm41_v1", "sm41", &changes) else {
        return;
    };
    let mut train = Train::alone(&definition);
    train.make_ready();
    train.notch_up_held(POSITION_7I, 0.0);
    train.hold(0.0, 5.0);
    assert!(groups(train.engine()).groups.is_any_tripped());
    assert!(groups(train.engine()).idle_causes.overcurrent);
    assert!(train.engine().traction.fuse_blown);
    train.hold(0.0, 10.0);
    assert!(current(&train) < 50.0, "{}", current(&train));
    assert!(train.rpm() < 480.0, "{}", train.rpm());
    while train.power_position() > 0 {
        train.notch_down();
    }
    train.hold(0.0, 1.0);
    assert!(!groups(train.engine()).idle_causes.any());
    assert!(!train.engine().traction.fuse_blown);
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_one_group_of_motors_the_engine_is_held_to_its_limit_and_the_current_to_half() {
    let Some(mut train) = locomotive(60.0) else { return };
    assert!(train.command(C::EmergencyMotorsSwitch { on: true }));
    assert_eq!(train.engine().controllers.disconnector.powered_axles, 2);
    train.notch_up_held(POSITION_7A, 0.0);
    train.hold(0.0, 20.0);
    // A: 1000-1300 A with the motors standing on 7a
    assert!((1000.0..1350.0).contains(&current(&train)), "{}", current(&train));
    approx(groups(train.engine()).groups.currents[1], 0.0, 1e-5);
    approx(groups(train.engine()).groups.bridge_current, 0.0, 1e-5);
    assert!(!groups(train.engine()).idle_causes.any());
    // running, the engine stays under the stop of the valve Tk
    train.hold(12.0, 30.0);
    let Some(fiz::Circuit::Exciter(config)) = &train.definition().fiz.diesel_electric.circuit else {
        panic!("the circuit of the SM41");
    };
    let governor = &train.engine().diesel.governor;
    assert!(governor.rack < config.one_group_rack + 0.005, "{}", governor.rack);
    assert!(governor.shaft_power / HORSE < 400.0, "{}", governor.shaft_power);
    assert!(current(&train) > 400.0, "{}", current(&train));
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_line_contactors_opened_over_x_wait_for_the_controller_back_on_x() {
    let Some(mut train) = cold() else { return };
    train.notch_up_held(POSITION_1A, 0.0);
    train.hold(0.0, 2.0);
    assert!(train.engine().traction.main.contactors.closed);
    train.engine_mut().traction.main.contactors.closed = false;
    train.hold(0.0, 2.0);
    assert!(!train.engine().traction.main.contactors.closed);
    assert!(current(&train) < 50.0, "{}", current(&train));
    train.notch_down();
    assert_eq!(train.power_position(), POSITION_X);
    train.hold(0.0, 1.0);
    assert!(train.engine().traction.main.contactors.closed);
}

#[test]
#[ignore = "needs the C++ sources"]
fn put_into_the_state_of_another_one_with_its_field_shunted_it_goes_on_as_that_one() {
    let Some(definition) = proposed("sm41_v1", "sm41") else {
        return;
    };
    let Some(mut train) = cold() else { return };
    train.notch_up_held(POSITION_7I, 45.0);
    train.hold(45.0, 30.0);
    assert!(is_shunted(&train));
    goes_on_alike(&mut train, &definition, 45.0);
}
