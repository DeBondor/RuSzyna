// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp
//! The SM31 (Fablok 411D) of its book started and driven, against the physics model the definition comes from: the
//! generator and its excitation, the relays of the field shunting, the governor, running on three motors.

use super::bench::{Bench, Fiz, SM31_BOOK, STEP, WAGON, near, sm31_driven, sm31_generator, sm31_regulated};
use crate::commands::VehicleCommand;
use crate::diesel::rows;
use crate::traction;

/// Kept from slipping, as the book measures the current of the short circuit with the locomotive braked.
const RIG: f64 = 0.6;
/// The current relay of the field shunting picks up at it \[A\].
const BLOCK: f64 = 272.5;

/// The voltage and the current of the generator \[kW\].
fn power(bench: &Bench) -> f64 {
    let traction = &bench.state().traction;
    traction.engine_voltage * traction.motor_current / 1000.0
}

/// Started, notched up to full power with the speed held.
fn at_full_power(fiz: &Fiz, speed: f64) -> Bench {
    let mut bench = Bench::started(fiz, speed);
    bench.notch_up_held(speed);
    assert!(bench.is_max_power());
    bench
}

fn going(fiz: &Fiz) -> Bench {
    let mut bench = Bench::started(fiz, 0.0);
    bench.drive(20);
    bench
}

/// The locomotive with a train of 1000 t: twenty wagons of 50 t.
fn with_train(fiz: &Fiz) -> Bench {
    let mut bench = Bench::new(fiz, 0.0);
    bench.add_wagons(&Fiz::of(WAGON).set("Param", "M", 50000), 20);
    assert!(bench.start_up(300));
    bench.release_brakes();
    bench.forward();
    bench.drive(20);
    bench
}

/// What the relays of the field shunting did through a run at full power.
#[derive(Debug, Default)]
struct Shunting {
    /// The speeds the stages came at \[km/h\].
    up: [Option<f64>; 2],
    /// The longest a motor took over the current of the block with the field shunted \[s\].
    longest_blocked: f64,
    blocked: f64,
    last: i32,
}

impl Shunting {
    fn run(bench: &mut Bench, seconds: u32) -> Self {
        let mut run = Self::default();
        for step in 0..seconds * 100 {
            if step % 100 == 0 {
                bench.attend();
            }
            bench.step();
            assert!(!bench.state().traction.fuse_blown);
            let state = bench.state();
            let motor =
                state.traction.motor_current.abs() / f64::from(state.controllers.disconnector.powered_axles);
            let stage = state.controllers.second;
            run.blocked = if stage > 0 && motor >= BLOCK {
                run.blocked + STEP
            } else {
                0.0
            };
            run.longest_blocked = f64::max(run.longest_blocked, run.blocked);
            for (over, up) in (1..).zip(&mut run.up) {
                if up.is_none() && stage >= over {
                    *up = Some(state.body.speed);
                }
            }
            run.last = stage;
        }
        run
    }
}

#[test]
fn alone_at_full_power_it_runs_off_and_shunts_its_field() {
    let mut bench = going(&Fiz::of(SM31_BOOK));
    bench.notch_up();
    assert!(bench.is_max_power() && bench.state().traction.main.contactors.closed);
    let mut stage = 0;
    for _ in 0..60 {
        bench.drive(1);
        stage = stage.max(bench.state().controllers.second);
        assert!(!bench.state().traction.fuse_blown);
    }
    // the model: 69.8 km/h 60 s after the start; the running resistance of the simulator is its own, so only a floor
    assert!(bench.speed() > 50.0, "{}", bench.speed());
    assert_eq!(stage, 2);
}

#[test]
fn relays_of_the_current_without_their_current_shunt_no_field() {
    let mut bench = at_full_power(&Fiz::of(SM31_BOOK).set("Engine", "RelayType", 3), 50.0);
    bench.hold_with(50.0, 10.0, |bench, _| {
        assert_eq!(bench.state().controllers.second, 0);
    });
}

#[test]
fn at_full_power_the_force_at_speed_is_that_of_the_model() {
    for (speed, force) in [
        (10.0, 238_314.0),
        (20.0, 127_414.0),
        (40.0, 63_783.0),
        (60.0, 41_932.0),
    ] {
        let mut bench = at_full_power(&sm31_generator(), speed);
        bench.hold(speed, 20.0);
        near(bench.state().traction.force, force, 0.08);
    }
}

#[test]
fn standing_at_full_power_the_motors_take_the_current_of_the_short_circuit_of_the_book() {
    let mut bench = Bench::started(&sm31_generator(), 0.0);
    bench.rig.track.friction = RIG;
    bench.notch_up_held(0.0);
    bench.hold(0.0, 20.0);
    let traction = &bench.state().traction;
    near(traction.motor_current, 3133.0, 60.0 / 3133.0);
    assert!(traction.engine_voltage < 130.0, "{}", traction.engine_voltage);
    assert!(!traction.fuse_blown);
}

#[test]
fn standing_notched_up_a_notch_a_second_the_current_follows_to_the_short_circuit() {
    let mut bench = Bench::started(&sm31_regulated(), 0.5);
    bench.rig.track.friction = RIG;
    bench.hold(0.5, 5.0);
    let mut highest = 0.0;
    let mut at_14 = 0.0;
    for second in 0..16 {
        if second < 11 {
            bench.notch(1);
        }
        bench.hold_with(0.5, 1.0, |bench, _| {
            highest = f64::max(highest, bench.state().traction.motor_current);
        });
        if second == 13 {
            at_14 = bench.state().traction.motor_current;
        }
    }
    assert!(bench.is_max_power());
    assert!(at_14 >= 0.95 * bench.state().traction.motor_current, "{at_14}");
    assert!(highest <= 3300.0, "{highest}");
}

#[test]
fn from_full_power_to_position_6_the_load_regulator_lags_then_settles() {
    let mut bench = at_full_power(&sm31_regulated(), 40.0);
    bench.hold(40.0, 30.0);
    while bench.state().controllers.main > 6 {
        bench.notch(-1);
    }
    // the model: 136 kW at 5.75 s, then up to 261 kW, within 2 % of it from about 16 s
    let mut powers = Vec::new();
    bench.hold_with(40.0, 30.0, |bench, time| powers.push((time, power(bench))));
    let last = powers.last().unwrap().1;
    let early = powers
        .iter()
        .filter(|(time, _)| *time <= 6.0)
        .fold(last, |lowest, (_, power)| lowest.min(*power));
    let settling = powers
        .iter()
        .rfind(|(_, power)| (power - last).abs() > 0.02 * last)
        .map_or(0.0, |(time, _)| *time);
    assert!(early < 0.6 * 261.0, "{early} kW");
    near(last, 261.0, 0.1);
    near(settling, 16.0, 3.0 / 16.0);
}

#[test]
fn alone_from_rest_the_relays_go_by_the_speed_and_the_current() {
    let mut bench = going(&sm31_driven());
    bench.notch_up();
    let run = Shunting::run(&mut bench, 60);
    near(bench.speed(), 69.8, 0.1);
    near(run.up[0].unwrap(), 30.0, 0.1);
    near(run.up[1].unwrap(), 43.0, 0.07);
    assert_eq!(run.last, 2);
}

#[test]
fn with_1000_t_it_gathers_speed_as_the_model_and_leaves_the_shunted_field_over_the_block() {
    let mut bench = with_train(&sm31_driven());
    bench.notch_up();
    let run = Shunting::run(&mut bench, 120);
    // the model: 32.2 km/h after 120 s
    near(bench.speed(), 32.2, 0.15);
    near(run.up[0].unwrap(), 30.0, 0.1);
    // the relay takes half a second to go down
    assert!(run.longest_blocked <= 0.5 + 2.0 * STEP, "{run:?}");
}

#[test]
fn over_80_km_h_the_force_goes_with_the_line_contactors_until_the_controller_was_at_0() {
    let fiz = sm31_regulated().set("Engine", "OverspeedExcitationOff", 80);
    let mut bench = at_full_power(&fiz, 70.0);
    bench.hold(81.0, 20.0);
    let cut = |bench: &Bench| {
        let traction = &bench.state().traction;
        assert!(traction.excitation.overspeed_tripped);
        assert!(!traction.main.contactors.closed);
        assert!(traction.force.abs() < 100.0, "{}", traction.force);
    };
    cut(&bench);
    // slower, the controller left at full power: still no force
    bench.hold(70.0, 20.0);
    assert!(bench.is_max_power());
    cut(&bench);
    // back to 0 and up again: the force as without the relay
    while bench.state().controllers.main > 0 {
        bench.notch(-1);
    }
    bench.hold(70.0, 2.0);
    assert!(!bench.state().traction.excitation.overspeed_tripped);
    bench.notch_up_held(70.0);
    bench.hold(70.0, 20.0);
    assert!(bench.state().traction.main.contactors.closed);
    let mut plain = at_full_power(&sm31_regulated(), 70.0);
    plain.hold(70.0, 20.0);
    near(bench.state().traction.force, plain.state().traction.force, 0.02);
}

#[test]
fn coasting_in_neutral_the_overspeed_relay_stays_picked_up() {
    // the traction, the relay with it, isn't worked out with the reverser in neutral
    let mut bench = at_full_power(
        &sm31_regulated().set("Engine", "OverspeedExcitationOff", 80),
        70.0,
    );
    bench.hold(81.0, 5.0);
    while bench.state().controllers.main > 0 {
        bench.notch(-1);
    }
    bench.command(VehicleCommand::DirectionBackward);
    assert_eq!(bench.state().controllers.direction, 0);
    let tripped = |bench: &Bench| bench.state().traction.excitation.overspeed_tripped;
    bench.hold(90.0, 5.0);
    assert!(tripped(&bench));
    bench.hold(75.0, 2.0);
    assert!(tripped(&bench));
    bench.command(VehicleCommand::DirectionForward);
    bench.hold(75.0, 2.0);
    assert!(!tripped(&bench));
}

#[test]
fn the_overspeed_relay_works_by_the_hyperbola_too() {
    let mut bench = at_full_power(
        &Fiz::of(SM31_BOOK).set("Engine", "OverspeedExcitationOff", 80),
        70.0,
    );
    bench.hold(81.0, 5.0);
    let traction = &bench.state().traction;
    assert!(traction.excitation.overspeed_tripped && !traction.main.contactors.closed);
    assert_eq!(traction.force, 0.0);
}

#[test]
fn the_braking_of_the_vigilance_takes_the_force_with_its_key() {
    let mut bench = at_full_power(
        &sm31_regulated().set("Engine", "SecurityExcitationOff", "Yes"),
        40.0,
    );
    bench.hold(40.0, 5.0);
    assert!(bench.state().traction.force > 10_000.0);
    // left unacknowledged until it brakes, then a few seconds more for the exciter to die out
    let mut braking = 0;
    for _ in 0..12_000 {
        bench.set_speed(40.0);
        bench.step();
        if bench.state().security.protection.security.is_braking() {
            braking += 1;
        }
        if braking >= 300 {
            break;
        }
    }
    assert_eq!(braking, 300);
    assert!(bench.state().traction.force.abs() < 100.0);
}

#[test]
fn at_full_power_the_fuel_follows_the_power_of_the_generator() {
    let mut bench = at_full_power(
        &sm31_regulated().engine(&[("FuelSFC", "225"), ("FuelIdle", "14.5")]),
        40.0,
    );
    bench.hold(40.0, 30.0);
    let before = bench.state().diesel.engine.fuel_used;
    let mut expected = 0.0;
    bench.hold_with(40.0, 60.0, |bench, _| {
        expected += (0.225 * bench.state().traction.engine_power + 14.5) / 3600.0 * STEP;
    });
    let burnt = (bench.state().diesel.engine.fuel_used - before) * 0.85;
    near(burnt / expected, 1.0, 0.01);
    // the generator at its power of the table, not the 15 % more of the way without one
    near(bench.state().traction.engine_power, power(&bench), 1e-9);
}

/// The governor with the generator, its exciter and its load regulator.
fn governed() -> Fiz {
    sm31_regulated().set("Engine", "DieselTorqueModel", "Yes")
}

#[test]
fn started_up_the_governor_holds_the_idling_revolutions() {
    let mut bench = Bench::started(&governed(), 0.0);
    bench.drive(30);
    near(bench.rpm(), 496.0, 0.005);
    let governor = &bench.state().diesel.governor;
    assert!(governor.engaged && governor.rack > 0.0 && governor.rack < 0.5);
}

#[test]
fn at_full_power_the_governor_holds_the_revolutions_and_goes_back_to_idling() {
    let mut bench = at_full_power(&governed(), 40.0);
    bench.hold(40.0, 30.0);
    bench.hold_with(40.0, 30.0, |bench, _| {
        assert!((980.0..1020.0).contains(&bench.rpm()), "{}", bench.rpm());
    });
    assert!(bench.state().traction.engine_power > 700.0);
    while bench.state().controllers.main > 0 {
        bench.notch(-1);
    }
    bench.hold(40.0, 30.0);
    near(bench.rpm(), 496.0, 0.005);
}

#[test]
fn without_the_characteristic_of_the_generator_the_governor_holds_too() {
    let mut bench = at_full_power(
        &Fiz::of(SM31_BOOK).set("Engine", "DieselTorqueModel", "Yes"),
        40.0,
    );
    bench.hold(40.0, 30.0);
    near(bench.rpm(), 1000.0, 0.02);
    assert!(bench.state().diesel.governor.rack > 0.5);
}

#[test]
fn with_1000_t_from_rest_the_engine_never_stalls() {
    let run = |fiz: &Fiz| {
        let mut bench = with_train(fiz);
        bench.notch_up();
        let mut lowest = f64::MAX;
        for _ in 0..120 {
            bench.drive(1);
            lowest = lowest.min(bench.rpm());
        }
        (bench.speed(), lowest)
    };
    let (ramped, _) = run(&sm31_driven());
    let (by_governor, lowest) = run(&sm31_driven().set("Engine", "DieselTorqueModel", "Yes"));
    near(by_governor, ramped, 0.05);
    assert!(lowest > 950.0, "{lowest}");
}

#[test]
fn with_broken_keys_of_the_governor_the_engine_stays_finite() {
    let mut bench = going(&sm31_driven().engine(&[
        ("DieselTorqueModel", "Yes"),
        ("EngineInertia", "0"),
        ("GovernorTi", "0"),
        ("GeneratorEff", "-1"),
        ("CrankingTime", "0"),
        ("GovernorGain", "0"),
    ]));
    bench.notch_up();
    bench.drive(30);
    assert!(bench.state().traction.force.is_finite());
    near(bench.rpm(), 1000.0, 0.05);
}

/// The positions running on three motors: 10 and 11 at the rows of 8 and 9.
const EMERGENCY: [&str; 12] = [
    "496 0 0 0",
    "496 0 0 0",
    "496 19 122 489",
    "496 78 202 1066",
    "496 104 245 1455",
    "568 188 348 1912",
    "640 288 442 2540",
    "712 384 514 2932",
    "784 473 589 3081",
    "856 582 667 3110",
    "784 473 589 3081",
    "856 582 667 3110",
];

fn three_motors(rows: &[&str]) -> Fiz {
    sm31_driven()
        .set("Engine", "PoweredAxlesEmergency", 3)
        .table("WWListEmergency", "END-WWLE", rows)
}

/// The revolutions and the power of the last position now.
fn top(bench: &Bench) -> (f64, f64) {
    let row = rows::top(bench.definition(), bench.state());
    (row.rpm, row.power)
}

fn switch_motors(bench: &mut Bench, on: bool) -> bool {
    bench.command(VehicleCommand::EmergencyMotorsSwitch { on })
}

#[test]
fn only_a_definition_with_the_keys_runs_on_a_part_of_its_motors_and_only_from_0() {
    let mut plain = Bench::new(&Fiz::of(SM31_BOOK), 0.0);
    assert!(!switch_motors(&mut plain, true));
    assert_eq!(top(&plain), (1000.0, 811.0));

    let mut bench = going(&three_motors(&EMERGENCY));
    bench.notch(1);
    assert!(!switch_motors(&mut bench, true));
    bench.notch(-1);
    assert!(switch_motors(&mut bench, true));
    assert_eq!(bench.state().controllers.disconnector.powered_axles, 3);
    assert_eq!(top(&bench), (856.0, 582.0));
    // the rows of all the motors stay
    assert_eq!(rows::normal(bench.definition(), 11).rpm, 1000.0);
    assert!(!switch_motors(&mut bench, true));
    assert!(switch_motors(&mut bench, false));
    assert_eq!(bench.state().controllers.disconnector.powered_axles, 6);
    assert_eq!(top(&bench), (1000.0, 811.0));
}

#[test]
fn on_three_motors_the_engine_runs_at_856_rpm_without_field_shunting() {
    let mut bench = going(&three_motors(&EMERGENCY));
    assert!(switch_motors(&mut bench, true));
    bench.notch_up();
    assert!(bench.is_max_power() && bench.state().traction.main.contactors.closed);
    assert_eq!(bench.turn(traction::generator_position), 9);
    for _ in 0..60 {
        bench.drive(1);
        assert_eq!(bench.state().controllers.second, 0);
    }
    near(bench.rpm(), 856.0, 0.005);
    assert!(bench.speed() > 20.0);
    assert!(bench.state().traction.engine_power < 600.0);
}

#[test]
fn a_short_list_of_the_emergency_positions_takes_the_rows_it_lacks_from_the_other_one() {
    let mut bench = going(&three_motors(&["496 0 0 0", "496 0 0 0", "496 16 113 400"]));
    assert!(switch_motors(&mut bench, true));
    let row = |position| rows::generator(bench.definition(), bench.state(), position);
    assert_eq!(row(2).power, 16.0);
    assert_eq!((row(11).rpm, row(11).power), (1000.0, 811.0));
    assert_eq!(row(12).rpm, 0.0);
    bench.notch_up();
    bench.drive(30);
    let force = bench.state().traction.force;
    assert!(force.is_finite() && force > 0.0, "{force}");
}
