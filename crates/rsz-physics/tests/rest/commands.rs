// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_commands.cpp
//! The commands which go along the control cable, and those an event of the scenery gives. What each of them does to a vehicle
//! is compared with the original by the scenarios of [`crate::reference`].

use glam::DVec3;
use proptest::prelude::*;
use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::commands::relay::{put_command, run_internal_command, set_internal_command};
use rsz_physics::commands::run::run_command;
use rsz_physics::commands::{WireCommand, parse_wire_command};
use rsz_physics::controllers::rows;
use rsz_physics::types::{Operation, Scope, Side};
use rsz_vehicle_def::fiz::Couplings;

use crate::train::{FULL_COUPLING, HOOK_AND_BRAKE_HOSE, Text, Train, assert_near, changed, real};

const WHOLE: Scope = Scope::Consist;

/// A command as one which comes along the cable.
fn run(
    train: &mut Train,
    index: usize,
    command: WireCommand,
    values: (f64, f64),
    couplings: Couplings,
) -> bool {
    train.turn(index, |turn| {
        run_command(turn, command, values.0, values.1, couplings, "")
    })
}

/// Three locomotives, the middle one facing backwards, as a train made up of whatever came to hand: the commands of the front
/// one go to the rear coupler of the middle one and from its front coupler to the front one of the last.
fn three(couplings: Couplings) -> Option<Train> {
    let mut train = Train::new();
    for cab in [1, 0, 0] {
        train.add(real("4e_v1/4e")?, cab, Couplings::default(), 0.0);
    }
    for (index, end) in [(0, End::Rear), (1, End::Front)] {
        let other = train.ids[index + 1];
        let joined = C::Attach {
            end,
            other,
            other_end: end,
            couplings,
            enforce: true,
            audible: false,
        };
        assert!(train.command(index, joined));
    }
    Some(train)
}

/// The same with the front cab active.
fn driven() -> Option<Train> {
    let mut train = three(FULL_COUPLING)?;
    assert!(train.command(0, C::CabActivisation { enforce: false }));
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_cab_goes_along_the_train_turned_round_for_a_vehicle_facing_backwards() {
    let Some(train) = driven() else { return };
    let cabs: Vec<i32> = (0..3).map(|index| train.state(index).cab.active).collect();
    assert_eq!(cabs, [1, -1, 1]);
    // the command is done in each vehicle and cleared
    for index in 1..3 {
        assert_eq!(train.state(index).pending_command.command, None);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_right_side_of_the_sender_is_the_left_one_of_a_vehicle_facing_backwards() {
    let Some(mut train) = driven() else { return };
    let permits = |train: &Train| {
        [0, 1, 2].map(|index| {
            let sides = &train.state(index).doors.sides;
            (sides[Side::Left].open_permit, sides[Side::Right].open_permit)
        })
    };
    let permit = |on| C::PermitDoors {
        side: Side::Right,
        on,
        scope: WHOLE,
    };
    train.command(0, permit(true));
    assert_eq!(permits(&train), [(false, true), (true, false), (false, true)]);
    train.command(0, permit(false));
    assert_eq!(permits(&train), [(false, false); 3]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_vehicles_past_one_on_the_control_cable_take_the_other_pantograph() {
    let Some(mut train) = driven() else { return };
    train.command(
        0,
        C::OperatePantographValve {
            end: End::Front,
            operation: Operation::Enable,
            scope: WHOLE,
        },
    );
    for (index, end) in [(0, End::Front), (1, End::Front), (2, End::Rear)] {
        assert!(
            train.state(index).electrics.pantographs[end].valve.enabled,
            "{index}"
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn sent_backwards_a_command_goes_no_further_than_the_sender() {
    let Some(mut train) = driven() else { return };
    // nothing is coupled at its front
    run(
        &mut train,
        0,
        WireCommand::DoorLock,
        (0.0, -1.0),
        Couplings::CONTROL,
    );
    assert!(!train.state(0).doors.lock_enabled);
    assert!(train.state(1).doors.lock_enabled);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_same_command_isnt_taken_a_second_time() {
    let Some(mut train) = driven() else { return };
    let mut give = || {
        train.turn(1, |turn| {
            set_internal_command(turn, WireCommand::DoorStep, 0.0, 1.0, Couplings::CONTROL)
        })
    };
    assert!(give());
    assert!(!give());
    // nothing to run
    assert!(!train.turn(0, run_internal_command));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_command_doesnt_pass_a_coupling_without_its_cable() {
    let Some(mut train) = three(HOOK_AND_BRAKE_HOSE) else {
        return;
    };
    run(
        &mut train,
        0,
        WireCommand::DoorLock,
        (0.0, 1.0),
        Couplings::CONTROL,
    );
    assert!(!train.state(0).doors.lock_enabled);
    assert!(train.state(1).doors.lock_enabled);
    // one of another coupling goes through it
    run(
        &mut train,
        0,
        WireCommand::DoorStep,
        (0.0, 1.0),
        Couplings::BRAKE_HOSE,
    );
    assert!(!train.state(1).doors.step_enabled);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_position_of_a_controller_out_of_its_range_isnt_taken() {
    // the positions are indices of the tables of the controllers, and an event of a scenery can send any number
    for path in [
        "4e_v1/4e",
        "et42_v2/112e-a",
        "su45_v2/301d",
        "sm42_v1/6d1",
        "21xm_v1/214ma",
        "3wl_v2/3wl",
    ] {
        let Some(definition) = real(path) else { return };
        let mut train = Train::new();
        train.add(definition, 1, Couplings::default(), 0.0);
        for value in [-1.0, -0.5, -1e10, 1e10] {
            let before = train.state(0).controllers.clone();
            for command in [WireCommand::MainController, WireCommand::SecondaryController] {
                run(&mut train, 0, command, (value, 1.0), Couplings::CONTROL);
            }
            let now = &train.state(0).controllers;
            assert_eq!(
                (now.main, now.second),
                (before.main, before.second),
                "{path} {value}"
            );
        }
    }
}

/// The wagon of the original's tests for the loads, with a command given at a place.
fn loading(text: &str, amount: f64, reach: f64, away: f64) -> Option<Train> {
    let mut train = Train::of(real("3wl_v2/3wl")?);
    assert!(train.state(0).load.capacity > 0.0);
    give(&mut train, text, amount, reach, away);
    Some(train)
}

fn give(train: &mut Train, text: &str, amount: f64, reach: f64, away: f64) {
    train.turn(0, |turn| {
        let place = turn.state().body.location + DVec3::X * away;
        put_command(turn, text, amount, reach, place);
    });
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_wagon_is_loaded_and_unloaded_by_commands_which_repeat_until_done() {
    let Some(mut train) = loading("Load=Coal", 12.0, 0.0, 0.0) else {
        return;
    };
    train.run(30.0);
    assert_near(train.state(0).load.amount.into(), 12.0, 0.1);
    assert_eq!(
        train.state(0).load.kind.as_ref().map(|kind| kind.name.as_str()),
        Some("coal")
    );
    assert_eq!(train.state(0).pending_command.command, None);

    give(&mut train, "UnLoad=Coal", 20.0, 0.0, 0.0);
    train.run(200.0);
    assert_eq!(train.state(0).load.amount, 0.0);
    assert_eq!(train.state(0).load.kind, None);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_load_the_wagon_doesnt_take_stays_a_command() {
    let Some(mut train) = loading("Load=passengers", 12.0, 0.0, 0.0) else {
        return;
    };
    train.run(10.0);
    assert_eq!(train.state(0).load.amount, 0.0);
    assert_eq!(train.state(0).pending_command.command, Some(WireCommand::Load));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn away_from_the_place_of_the_command_nothing_is_loaded() {
    let Some(mut train) = loading("Load=Coal", 12.0, 5.0, 100.0) else {
        return;
    };
    train.run(10.0);
    assert_eq!(train.state(0).load.amount, 0.0);
    assert_eq!(train.state(0).load.since_change, 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn unloading_an_empty_wagon_isnt_done() {
    let Some(mut train) = loading("UnLoad=Coal", 12.0, 0.0, 0.0) else {
        return;
    };
    train.run(10.0);
    assert_eq!(train.state(0).pending_command.command, Some(WireCommand::Unload));
}

/// Any number there is, those which aren't numbers too.
fn any_number() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<f64>(),
        -100.0..100.0_f64,
        (-20..300_i32).prop_map(f64::from),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
    ]
}

fn any_name() -> impl Strategy<Value = String> {
    let known = (0..WireCommand::NAMED.len()).prop_map(|at| WireCommand::NAMED[at].name().to_owned());
    prop_oneof![known, "(Un)?Load=[a-zA-Z=]{0,8}", ".{0,20}"]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A scenery is a file of a stranger: whatever its events send, the vehicle goes on.
    #[test]
    fn no_command_of_a_scenery_stops_the_program(
        commands in prop::collection::vec((any_name(), any_number(), any_number(), any_number()), 1..12)
    ) {
        let mut train = Train::new();
        for cab in [1, 0] {
            train.add(Text::wagon().set("Load:", "MaxLoad", 20).set("Load:", "LoadAccepted", "coal").read(), cab, FULL_COUPLING, 0.0);
        }
        for (name, first, second, place) in commands {
            let known = parse_wire_command(&name);
            train.turn(0, |turn| put_command(turn, &name, first, second, DVec3::new(place, 0.0, 0.0)));
            train.step();
            if let Some((command, _)) = known {
                run(&mut train, 1, command, (first, second), Couplings::CONTROL);
            }
            train.step();
            let amount = train.state(0).load.amount;
            prop_assert!((0.0..=20.0).contains(&amount), "{amount}");
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_current_of_the_automatic_start_doesnt_wait_in_a_vehicle_which_has_it() {
    let Some(mut train) = real("4e_v1/4e").map(Train::of) else {
        return;
    };
    let series = train.vehicle(0).definition().fiz.series.clone();
    let (low, high) = (series.min_current_low, series.min_current_high);
    assert!(high > low);
    let current = |train: &Train| train.state(0).traction.min_current;
    let switch = |on| C::MinCurrentSwitch { on };
    let give = |train: &mut Train| {
        train.turn(0, |turn| {
            set_internal_command(turn, WireCommand::MinCurrentSwitch, 1.0, 1.0, Couplings::CONTROL);
            run_internal_command(turn)
        })
    };
    assert_eq!(current(&train), low);
    train.command(0, switch(true));
    assert_eq!(current(&train), high);
    assert!(give(&mut train));
    assert_eq!(train.state(0).pending_command.command, None);
    // the switch of its own cab holds, the command doesn't set the high current back
    train.command(0, switch(false));
    train.run(0.1);
    assert_eq!(current(&train), low);
    // nor in a vehicle without the switch
    let mut wagon = Train::of(real("3wl_v2/3wl").unwrap());
    assert!(give(&mut wagon));
    assert_eq!(wagon.state(0).pending_command.command, None);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_blowers_switched_by_hand_follow_the_switch_of_the_cab() {
    for path in ["su45_v2/301d", "su46_v2/303d"] {
        let Some(definition) = real(path) else { return };
        let mut train = Train::new();
        for cab in [1, 0] {
            train.add(definition.clone(), cab, FULL_COUPLING, 0.0);
        }
        train.command(0, C::CabActivisation { enforce: false });
        for end in End::BOTH {
            let scope = WHOLE;
            for on in [true, false] {
                train.command(0, C::MotorBlowersSwitch { on, end, scope });
                for car in 0..2 {
                    assert_eq!(train.state(car).traction.blowers[end].enabled, on, "{path} {car}");
                }
            }
            for on in [true, false] {
                train.command(0, C::MotorBlowersSwitchOff { on, end, scope });
                assert_eq!(train.state(1).traction.blowers[end].disabled, on, "{path}");
            }
        }
    }
    // those which start with the converter don't take it
    let mut unit = Train::of(real("elf_v1/21we-a").unwrap());
    for (command, end) in [
        (WireCommand::MotorBlowersFrontSwitch, End::Front),
        (WireCommand::MotorBlowersRearSwitch, End::Rear),
    ] {
        let enabled = unit.state(0).traction.blowers[end].enabled;
        let asked = if enabled { 0.0 } else { 1.0 };
        run(&mut unit, 0, command, (asked, 1.0), Couplings::CONTROL);
        assert_eq!(unit.state(0).traction.blowers[end].enabled, enabled);
    }
}

/// A train of the SN61 with everything ready for its engines to start: the battery, the cab and the pumps on, the pressure of the
/// oil up, and the controller at the first position which gives them fuel.
fn railcars(count: usize, changes: &[(&str, &str, &str)]) -> Option<Train> {
    let mut train = Train::new();
    for at in 0..count {
        let coupling = if at == 0 {
            Couplings::default()
        } else {
            FULL_COUPLING
        };
        train.add(
            changed("pkp/sn61_v2/sn61", changes)?,
            i32::from(at == 0),
            coupling,
            0.0,
        );
    }
    let scope = Scope::Consist;
    train.command(0, C::BatterySwitch { on: true, scope });
    train.command(0, C::CabActivisation { enforce: false });
    train.command(0, C::OilPumpSwitch { on: true, scope });
    train.command(0, C::FuelPumpSwitch { on: true, scope });
    let gives_fuel = |train: &Train| {
        let position = train.state(0).controllers.main;
        rows::resistors(train.vehicle(0).definition(), position).motors != 0
    };
    while !gives_fuel(&train) && train.command(0, C::IncMainCtrl { speed: 1 }) {}
    train.run(20.0);
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_engine_stopped_while_it_is_started_stays_stopped_with_those_coupled_to_it() {
    let scope = Scope::Consist;
    for stopped in [false, true] {
        let Some(mut train) = railcars(2, &[("Engine:", "OilMinPressure", "0.25")]) else {
            return;
        };
        let running = |train: &Train, at: usize| {
            let state = train.state(at);
            let least = train.vehicle(at).definition().fiz.diesel.min_revolutions;
            state.traction.main.line_breaker.closed && state.traction.revolutions > 0.5 * least
        };
        assert!(train.command(0, C::MainSwitch { on: true, scope }));
        // the oil pump runs from the start of the engine on, and takes some 7 s to the least pressure
        train.run(3.0);
        for at in 0..2 {
            let state = train.state(at);
            assert!(state.diesel.engine.startup_requested && state.diesel.oil_pump.active);
            assert!(!state.traction.main.line_breaker.closed);
        }
        if stopped {
            // the cab takes the answer for the engine stopped
            assert!(train.command(0, C::MainSwitch { on: false, scope }));
            train.run(1.0);
            for at in 0..2 {
                let diesel = &train.state(at).diesel;
                assert!(!diesel.engine.startup_requested && !diesel.oil_pump.active);
            }
        }
        train.run(20.0);
        for at in 0..2 {
            assert_eq!(
                train.state(at).traction.main.line_breaker.closed,
                !stopped,
                "{at}"
            );
        }
        if stopped {
            // and it starts as usual the next time
            assert!(train.command(0, C::MainSwitch { on: true, scope }));
            train.run(20.0);
            assert!(running(&train, 0) && running(&train, 1));
        }
    }
}
