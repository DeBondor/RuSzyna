// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sp32.cpp
//! The SP32 the original proposes, against the manual of its maker ("Obsługa i utrzymanie lokomotywy spalinowej serii SP32") and
//! the model made of it.

use std::sync::Arc;

use rsz_core::End;
use rsz_vehicle_def::fiz;

use super::train::Train;
use super::{approx, goes_on_alike, groups};
use crate::commands::VehicleCommand as C;
use crate::definition::VehicleDefinition;
use crate::state::VehicleState;
use crate::traction::circuits::testing::{proposed, proposed_changed};
use crate::traction::circuits::{CircuitState, CircuitView, alternator::AlternatorState};
use crate::traction::gauges::show_current;
use crate::types::Scope;

/// The most the regulator lets the alternator give \[A\].
const LIMIT: f64 = 2351.0;

/// Started, the brakes released and the cylinders let off, without which the pressure switch keeps the line contactors open.
fn ready(definition: &Arc<VehicleDefinition>) -> Train {
    let mut train = Train::alone(definition);
    train.make_ready();
    for _ in 0..60 {
        if train.engine().air.brakes.cylinder_pressure <= 0.3 {
            break;
        }
        train.wait(1);
    }
    assert!(train.engine().air.brakes.cylinder_pressure <= 0.3);
    train
}

fn locomotive() -> Option<Train> {
    Some(ready(&proposed("sp32_v1", "sp32")?))
}

/// With the windings of the motors at the resistance of their continuous rating from the start, as the model has them: the file
/// gives it at 135 degrees, and a test begins at the temperature of the air.
fn warm() -> Option<Arc<VehicleDefinition>> {
    proposed_changed("sp32_v1", "sp32", &[("ResistanceTemp=135", "ResistanceTemp=20")])
}

fn circuit(state: &VehicleState) -> &AlternatorState {
    match &state.traction.circuit {
        Some(CircuitState::Alternator(circuit)) => circuit,
        other => panic!("{other:?}"),
    }
}

fn config(train: &Train) -> &fiz::AlternatorCircuit {
    match &train.definition().fiz.diesel_electric.circuit {
        Some(fiz::Circuit::Alternator(circuit)) => circuit,
        other => panic!("{other:?}"),
    }
}

fn excitation(train: &Train) -> f64 {
    circuit(train.engine()).excitation(config(train))
}

fn stage(train: &Train) -> i32 {
    circuit(train.engine()).voltage_relays.stage
}

/// To the last position and through the stages of the field shunting as a train which gathers speed goes: the last 20 km/h at
/// 1 km/h a second. Returns the mean force \[kN\] once it is steady.
fn gather(train: &mut Train, speed: f64) -> f64 {
    let from = (speed - 20.0).max(3.0);
    train.notch_up_held(16, from);
    assert!(train.is_max_power());
    train.hold(from, 15.0);
    for step in 1..=20 {
        let at = f64::from(step) / 20.0;
        train.hold(from + (speed - from) * at, (speed - from) / 20.0);
    }
    train.hold(speed, 25.0);
    0.001 * train.mean_held(speed, 5.0, |state| state.traction.force)
}

#[test]
#[ignore = "needs the C++ sources"]
fn started_the_engine_idles_at_750_rpm_and_the_alternator_gives_nothing() {
    let Some(definition) = proposed("sp32_v1", "sp32") else {
        return;
    };
    let mut train = Train::alone(&definition);
    train.start_up();
    train.wait(20);
    approx(train.rpm(), 750.0, 0.01);
    approx(groups(train.engine()).last.current, 0.0, 1e-5);
    approx(train.force(), 0.0, 1e-5);
    approx(excitation(&train), 0.0, 1e-5);
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_the_last_position_the_tractive_effort_is_that_of_the_model_and_of_the_manual() {
    // the speed [km/h], the force of the model and that of the manual, fig. 2, curve 1, new tyres [kN]
    let efforts = [
        (5.0, 199.9, 200.7),
        (10.0, 199.6, 200.7),
        (12.0, 173.2, 173.2),
        (15.0, 148.6, 148.6),
        (20.0, 114.8, 114.8),
        (25.0, 97.3, 97.3),
        (30.0, 85.5, 85.5),
        (40.0, 67.6, 67.6),
        (50.0, 52.8, 54.6),
        (60.0, 44.5, 44.5),
        (70.0, 37.9, 37.7),
        (80.0, 31.8, 32.5),
        (90.0, 28.3, 29.1),
        (99.0, 25.5, 27.1),
    ];
    let Some(definition) = warm() else { return };
    for (speed, model, manual) in efforts {
        let mut train = ready(&definition);
        let force = gather(&mut train, speed);
        let shared = groups(train.engine()).clone();
        assert!(!shared.idle_causes.any());
        // with a shunted field the motor loses less here than in the model: up to 60 km/h the force is the model's, over it up
        // to 9 % more, which is no further from the manual than the model is
        let most = if speed <= 60.0 { 1.035 } else { 1.09 };
        assert!(
            (model * 0.97..=model * most).contains(&force),
            "{speed} km/h: {force} kN"
        );
        approx(force, manual, 0.05);
        approx(train.rpm(), 1500.0, 0.02);
        assert!(shared.last.current <= LIMIT * 1.01);
        // the voltmeter and the ammeters show the alternator and each group of motors
        approx(train.engine().traction.engine_voltage, shared.last.voltage, 1e-5);
        let shown = train.turn(|turn| show_current(turn, 1) + show_current(turn, 2));
        approx(shown, shared.last.current, 0.01);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn with_the_train_heated_the_tractive_effort_is_that_of_the_manual_and_the_engine_keeps_850_rpm() {
    // The force of the model with 250 kW of heating and that of fig. 2, curve 2 [kN]. The model counts 80 kW of auxiliaries
    // where the power balance of the manual leaves 45 kW, so at full power it gives less than the manual, and than this.
    let heated = [
        (20.0, 90.2, 90.6),
        (30.0, 61.8, 66.5),
        (40.0, 46.5, 50.2),
        (60.0, 30.6, 32.3),
        (80.0, 22.0, 24.2),
    ];
    let Some(definition) = warm() else { return };
    for (speed, model, manual) in heated {
        let mut train = ready(&definition);
        // switched on with the engine idling, it doesn't stall it
        train.command(C::HeatingSwitch {
            on: true,
            scope: Scope::Consist,
        });
        let mut lowest = f64::MAX;
        for _ in 0..30 {
            train.wait(1);
            lowest = lowest.min(train.rpm());
        }
        assert!(lowest > 600.0, "{lowest}");
        approx(train.rpm(), 850.0, 0.01);
        let force = gather(&mut train, speed);
        approx(force, manual, 0.06);
        assert!(force >= model, "{speed} km/h: {force} kN");
        approx(train.rpm(), 1500.0, 0.02);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn each_position_has_its_revolutions_and_no_more_than_its_power() {
    for position in [1, 3, 6, 9, 12, 14, 16] {
        let Some(mut train) = locomotive() else { return };
        train.notch_up_held(position, 30.0);
        train.hold(30.0, 40.0);
        let shaft = train.mean_held(30.0, 5.0, |state| state.diesel.governor.shaft_power);
        // steady: the governor and the regulator don't hunt
        let (mut low, mut high) = (f64::MAX, 0.0_f64);
        train.hold_with(30.0, 10.0, |train| {
            low = low.min(train.rpm());
            high = high.max(train.rpm());
        });
        assert!(high - low < 5.0, "from {low} to {high}");
        let at = position as usize;
        let schedule = config(&train).motors.schedule[at];
        approx(
            train.rpm(),
            train.definition().fiz.diesel_electric.positions[at].rpm,
            0.01,
        );
        assert!(shaft <= schedule * 1.02, "{shaft} of {schedule}");
        if excitation(&train) < 0.999 {
            // the regulator holds the engine on its schedule wherever the alternator can take that much
            approx(shaft, schedule, 0.02);
        }
        assert!(train.force() > 0.0);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_stages_of_field_shunting_come_in_near_49_and_71_km_h() {
    let Some(definition) = warm() else { return };
    let mut train = ready(&definition);
    train.notch_up_held(16, 30.0);
    train.hold(30.0, 20.0);
    let mut came_in = Vec::new();
    let mut last = 0;
    // 0.5 km/h a second
    for step in 0..=1300 {
        let speed = 30.0 + 0.05 * f64::from(step);
        train.hold(speed, 0.1);
        if stage(&train) != last {
            last = stage(&train);
            came_in.push((last, speed));
        }
    }
    // no hunting: each stage came in once
    let [(1, first), (2, second)] = came_in[..] else {
        panic!("{came_in:?}")
    };
    approx(first, 48.9, 0.04);
    approx(second, 71.2, 0.04);
}

#[test]
#[ignore = "needs the C++ sources"]
fn standing_on_the_last_position_the_current_stays_at_the_limit_of_the_regulator() {
    let Some(mut train) = locomotive() else { return };
    let mut greatest = 0.0_f64;
    for step in 0..120 {
        if step % 2 == 0 && train.power_position() < 16 {
            train.notch_up();
        }
        train.hold_with(0.5, 0.25, |train| {
            greatest = greatest.max(groups(train.engine()).last.current)
        });
    }
    approx(groups(train.engine()).last.current, LIMIT, 0.03);
    assert!(greatest < LIMIT * 1.08, "{greatest}");
    assert!(!train.engine().traction.fuse_blown);
    assert!(!groups(train.engine()).groups.is_any_tripped());
}

#[test]
#[ignore = "needs the C++ sources"]
fn started_from_rest_alone_it_gets_away_and_reaches_its_top_speed() {
    let Some(mut train) = locomotive() else { return };
    let (mut time, mut at_60, mut changes, mut last) = (0, 0, 0, 0);
    while time < 300 && train.engine().body.velocity * 3.6 < 98.0 {
        if train.power_position() < 16 {
            train.notch_up();
        }
        train.wait(1);
        time += 1;
        changes += i32::from(stage(&train) != last);
        last = stage(&train);
        if at_60 == 0 && train.engine().body.velocity * 3.6 >= 60.0 {
            at_60 = time;
        }
    }
    assert!(at_60 > 0);
    assert!(train.engine().body.velocity * 3.6 >= 98.0);
    assert_eq!((last, changes), (2, 2));
    assert!(!train.engine().traction.fuse_blown);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_rheostatic_brake_gives_the_force_of_the_model() {
    // the speed [km/h] and the force of the model at full effort [kN]
    for (speed, model) in [(50.0, 122.0), (100.0, 64.0)] {
        let Some(mut train) = locomotive() else { return };
        train.hold(speed, 5.0);
        assert!(train.command(C::DynamicBrakeLevelSet { position: 1.0 }));
        train.hold(speed, 10.0);
        approx(0.001 * train.engine().diesel.dynamic_brake.force, model, 0.03);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_water_too_hot_picks_the_fault_relay_up() {
    let Some(mut train) = locomotive() else { return };
    train.notch_up_held(16, 40.0);
    train.hold(40.0, 20.0);
    assert!(train.force() > 40000.0, "{}", train.force());
    assert!(!groups(train.engine()).idle_causes.any());
    // over WaterMaxTemperature=90
    let heat = &mut train.engine_mut().diesel.heat;
    heat.water_temperature = 93.0;
    heat.radiator_temperature = 93.0;
    heat.gauge = 93.0;
    train.hold(40.0, 20.0);
    assert!(groups(train.engine()).idle_causes.water_temperature);
    // the motors turn without a current, their losses alone hold the wheels back
    approx(groups(train.engine()).last.current, 0.0, 1e-5);
    assert!(train.force().abs() < 1500.0, "{}", train.force());
    approx(train.rpm(), 750.0, 0.03);
    assert!(train.engine().traction.main.line_breaker.closed);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_blowers_of_the_motors_run_with_the_drive_and_stop_after_it() {
    let Some(mut train) = locomotive() else { return };
    let blowers =
        |train: &Train| End::BOTH.map(|end| f64::from(train.engine().traction.blowers[end].revolutions));
    train.hold(0.0, 30.0);
    approx(blowers(&train)[0], 0.0, 1e-5);
    train.notch_up_held(4, 20.0);
    train.hold(20.0, 30.0);
    approx(blowers(&train)[0], 2850.0, 0.01);
    approx(blowers(&train)[1], 2850.0, 0.01);
    while train.power_position() > 0 {
        train.notch_down();
    }
    train.hold(0.0, 60.0);
    approx(blowers(&train)[0], 0.0, 1e-5);
}

#[test]
#[ignore = "needs the C++ sources"]
fn put_into_the_state_of_another_one_with_its_field_shunted_it_goes_on_as_that_one() {
    let Some(definition) = proposed("sp32_v1", "sp32") else {
        return;
    };
    let mut train = ready(&definition);
    train.notch_up_held(16, 40.0);
    train.hold(40.0, 15.0);
    for step in 0..=200 {
        train.hold(40.0 + 0.1 * f64::from(step), 0.1);
    }
    train.hold(60.0, 4.0);
    assert_eq!(stage(&train), 1);
    assert_eq!(
        CircuitView::in_charge(train.definition(), train.engine()).map(|view| view.stage()),
        Some(1)
    );
    goes_on_alike(&mut train, &definition, 60.0);
}
