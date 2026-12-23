// SPDX-License-Identifier: MPL-2.0
//! The commands of a scenery, and the orders they make.

use rsz_core::{End, VehicleId};
use rsz_physics::types::{Horns, LampSet};
use rsz_scenery::timetable::Timetable;
use rsz_vehicle::lights::HEAD_OF_TRAIN;
use rsz_vehicle_def::fiz::Couplings;

use crate::hints::Hint;
use crate::orders::{Orders, Orders as O};
use crate::state::StopReason;
use crate::testing::{Yard, stop, track};
use crate::told::Told;

/// A train of three with the computer in the first one, 100 m from the start of the line.
fn yard() -> (Yard, VehicleId) {
    yard_with(false)
}

fn yard_with(person: bool) -> (Yard, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.train("t", "line", 200.0, 3, person);
    (yard, id)
}

/// His orders after the one to wait.
fn orders(yard: &Yard, id: VehicleId) -> Vec<Orders> {
    yard.driver(id)
        .assignment
        .list
        .all()
        .iter()
        .copied()
        .skip(1)
        .collect()
}

fn after(text: &str, values: [f64; 2]) -> (Yard, VehicleId) {
    let (mut yard, id) = yard();
    yard.say(id, text, values);
    (yard, id)
}

#[test]
fn a_speed_makes_a_train_or_shunting_of_him() {
    let (yard, id) = after("SetVelocity", [60.0, 40.0]);
    let driver = yard.driver(id);
    assert_eq!(orders(&yard, id), [O::OBEY_TRAIN]);
    assert_eq!((driver.speeds.signal, driver.speeds.next), (60.0, 40.0));
    assert!(!driver.flags.stop_here);

    let (mut yard, id) = after("ShuntVelocity", [25.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::SHUNT]);
    assert_eq!(yard.driver(id).assignment.shunt_speed, 25.0);
    // -1 is no speed to shunt at: the one before stays
    yard.say(id, "ShuntVelocity", [-1.0, 0.0]);
    assert_eq!(yard.driver(id).assignment.shunt_speed, 25.0);
    // the same signal at stop
    yard.say(id, "ShuntVelocity", [0.0, 0.0]);
    let driver = yard.driver(id);
    assert!(driver.flags.stop_here);
    assert_eq!(
        (driver.speeds.signal, driver.stop_reason),
        (0.0, StopReason::Command)
    );
    // and as a train he goes on from it
    yard.say(id, "SetVelocity", [-1.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::OBEY_TRAIN]);
    assert_eq!(yard.driver(id).stop_reason, StopReason::None);
}

#[test]
fn a_signal_at_stop_doesnt_change_what_he_does() {
    let (yard, id) = after("SetVelocity", [0.0, 0.0]);
    assert_eq!(orders(&yard, id), []);
    assert!(yard.driver(id).flags.stop_here);
}

#[test]
fn the_engine_is_started_before_anything_else() {
    let (mut yard, id) = yard();
    yard.with(id, |driver, _| driver.power.engine_active = false);
    yard.say(id, "SetVelocity", [60.0, 40.0]);
    assert_eq!(orders(&yard, id), [O::PREPARE_ENGINE, O::OBEY_TRAIN]);
    assert_eq!(yard.driver(id).assignment.list.current(), O::PREPARE_ENGINE);
    yard.say(id, "Prepare_engine", [0.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::RELEASE_ENGINE]);
    yard.say(id, "Prepare_engine", [1.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::PREPARE_ENGINE]);
}

#[test]
fn he_turns_round_and_goes_on_with_what_he_did() {
    let (yard, id) = after("Change_direction", [0.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::CHANGE_DIRECTION, O::SHUNT]);
    assert_eq!(yard.driver(id).assignment.wanted_direction, -1);

    let (mut yard, id) = after("SetVelocity", [60.0, 40.0]);
    yard.say(id, "Change_direction", [0.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::CHANGE_DIRECTION, O::OBEY_TRAIN]);
}

#[test]
fn he_turns_towards_a_place_or_away_from_it() {
    for (at, number, wanted) in [(500.0, 1.0, 1), (500.0, -1.0, -1), (0.0, 1.0, -1), (0.0, -1.0, 1)] {
        let (mut yard, id) = yard();
        let command = rsz_events::Contents::new("Change_direction", [number, 0.0]);
        let place = Some(rsz_core::glam::DVec3::new(3.0, 0.0, at));
        assert!(yard.act(|around, drivers| drivers.command(around, id, &command, place)));
        assert_eq!(
            yard.driver(id).assignment.wanted_direction,
            wanted,
            "{at} {number}"
        );
        assert_eq!(orders(&yard, id).contains(&O::CHANGE_DIRECTION), wanted == -1);
    }
}

#[test]
fn the_numbers_of_shunting_make_the_orders() {
    // the vehicles, the couplings, the orders, whether he waits for a signal, the way wanted
    let cases: [([f64; 2], &[Orders], bool, i8); 8] = [
        ([-1.0, 0.0], &[O::SHUNT], false, 1),
        ([-2.0, 0.0], &[O::SHUNT], true, 1),
        ([-1.0, 3.0], &[O::CONNECT, O::SHUNT], false, 1),
        (
            [-1.0, -3.0],
            &[O::CONNECT, O::CHANGE_DIRECTION, O::SHUNT],
            false,
            -1,
        ),
        (
            [-2.0, -3.0],
            &[O::CONNECT, O::CHANGE_DIRECTION, O::SHUNT],
            true,
            -1,
        ),
        (
            [-3.0, -3.0],
            &[O::CONNECT, O::CHANGE_DIRECTION, O::OBEY_TRAIN],
            true,
            -1,
        ),
        (
            [1.0, 3.0],
            &[O::CONNECT, O::CHANGE_DIRECTION, O::DISCONNECT, O::SHUNT],
            false,
            -1,
        ),
        ([0.0, 0.0], &[O::DISCONNECT, O::SHUNT], false, 1),
    ];
    for (values, expected, waits, wanted) in cases {
        let (yard, id) = after("Shunt", values);
        let driver = yard.driver(id);
        assert_eq!(orders(&yard, id), expected, "{values:?}");
        assert_eq!(driver.flags.stop_here, waits, "{values:?}");
        assert_eq!(driver.assignment.wanted_direction, wanted, "{values:?}");
        assert_eq!(driver.assignment.couplings, Couplings(values[1].abs() as u32));
        let keeps = (values[0] >= 0.0).then_some(values[0] as u32);
        assert_eq!(driver.assignment.keep_vehicles, keeps, "{values:?}");
    }
    // pushing without coupling: with the couplings over 0 he goes on the way he went
    let (yard, id) = after("Loose_shunt", [1.0, 3.0]);
    let turns = [
        O::CONNECT,
        O::CHANGE_DIRECTION,
        O::DISCONNECT,
        O::CHANGE_DIRECTION,
        O::LOOSE_SHUNT,
    ];
    assert_eq!(orders(&yard, id), turns);
    assert_eq!(yard.driver(id).assignment.wanted_direction, 1);
    let (yard, id) = after("Loose_shunt", [-3.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::BANK]);
}

#[test]
fn an_engine_ahead_of_nothing_only_stands_when_told_to_uncouple() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.train("t", "line", 200.0, 1, false);
    yard.say(id, "Shunt", [0.0, 0.0]);
    let driver = yard.driver(id);
    assert_eq!(orders(&yard, id), [O::SHUNT]);
    assert!(driver.flags.stop_here);
    assert_eq!(driver.stop_reason, StopReason::Coupling);
}

#[test]
fn he_jumps_among_his_orders() {
    let (mut yard, id) = after("Shunt", [-1.0, 3.0]);
    let at = |yard: &Yard| yard.driver(id).assignment.list.position();
    yard.say(id, "Jump_to_order", [-1.0, 0.0]);
    assert_eq!(
        (at(&yard), yard.driver(id).assignment.list.current()),
        (2, O::SHUNT)
    );
    yard.say(id, "Jump_to_first_order", [0.0, 0.0]);
    assert_eq!(
        (at(&yard), yard.driver(id).assignment.list.current()),
        (1, O::CONNECT)
    );
    yard.say(id, "Jump_to_order", [2.0, 0.0]);
    assert_eq!(at(&yard), 2);
    // the first one can't be told apart from the one to wait
    yard.say(id, "Jump_to_order", [0.0, 0.0]);
    assert_eq!(at(&yard), 1);
    for past in [64.0, 1e300, -2.0, f64::NAN] {
        yard.say(id, "Jump_to_order", [2.0, 0.0]);
        yard.say(id, "Jump_to_order", [past, 0.0]);
        let expected = if past.is_nan() { 1 } else { 2 };
        assert_eq!(at(&yard), expected, "{past}");
    }
}

#[test]
fn he_waits_longer_at_a_stop_or_for_other_orders() {
    let (mut yard, id) = after("SetVelocity", [60.0, 40.0]);
    yard.with(id, |driver, _| driver.wait(20.0));
    yard.say(id, "Wait_for_orders", [30.0, 0.0]);
    assert_eq!(yard.driver(id).timers.stop, 30.0);
    assert_eq!(orders(&yard, id), [O::OBEY_TRAIN]);
    yard.say(id, "Wait_for_orders", [0.0, 0.0]);
    assert_eq!(orders(&yard, id), []);
}

#[test]
fn the_horn_the_radio_and_the_lamps() {
    let (mut yard, id) = after("Warning_signal", [1.5, 2.0]);
    let horns = |yard: &Yard| yard.vehicles.fleet().vehicle(id).expect("there").state.cab.horns;
    assert_eq!((yard.driver(id).timers.warning, horns(&yard)), (1.5, Horns(2)));
    let told = yard.told();
    assert!(
        matches!(
            &told[..],
            [Told::HornRequested {
                time: 1.5,
                horns: Horns(2),
                ..
            }]
        ),
        "{told:?}"
    );
    yard.say(id, "Radio_channel", [3.0, 0.0]);
    assert_eq!(yard.driver(id).service.radio_channel, 3);
    yard.say(id, "Radio_channel", [-1.0, 0.0]);
    assert_eq!(yard.driver(id).service.radio_channel, 3);
    // Pc1 but for the upper lamp, and at the rear the usual ones; only for a train
    yard.say(id, "SetVelocity", [60.0, 40.0]);
    yard.say(id, "SetLights", [17.0, -1.0]);
    let lights = yard.driver(id).assignment.lights;
    assert_eq!(lights[End::Rear], None);
    let head = HEAD_OF_TRAIN.without(LampSet::HEADLIGHT_UPPER);
    assert_eq!(lights[End::Front], Some(head));
    let lit = &yard
        .vehicles
        .fleet()
        .vehicle(id)
        .expect("there")
        .state
        .electrics
        .lights
        .lit;
    assert_eq!(lit[End::Front], head);
    yard.say(id, "Shunt", [-1.0, 0.0]);
    yard.say(id, "Jump_to_first_order", [0.0, 0.0]);
    assert_eq!(yard.driver(id).assignment.lights[End::Front], None);
}

#[test]
fn a_person_tunes_the_radio_and_sounds_the_horn_by_himself() {
    let (mut yard, id) = yard_with(true);
    let channel = yard.driver(id).service.radio_channel;
    yard.say(id, "Radio_channel", [channel as f64 + 3.0, 0.0]);
    assert_eq!(yard.driver(id).service.radio_channel, channel);
    yard.say(id, "Warning_signal", [1.5, 2.0]);
    assert!(yard.driver(id).hints.has(Hint::HornOn));
    let state = &yard.vehicles.fleet().vehicle(id).expect("there").state;
    assert!(state.cab.horns.is_none());
}

#[test]
fn a_signal_of_the_train_is_asked_for_by_its_number() {
    let (mut yard, id) = yard();
    for (number, on, expected) in [
        (30.0, 1.0, [true, false]),
        (31.0, 1.0, [false, true]),
        (31.0, 0.0, [false, false]),
        (5.0, 1.0, [false, false]),
    ] {
        yard.say(id, "SetSignal", [number, on]);
        let flags = &yard.driver(id).flags;
        assert_eq!([flags.signal_pc6, flags.signal_a1], expected, "{number} {on}");
    }
}

#[test]
fn what_isnt_for_a_driver_goes_to_his_vehicle() {
    let (mut yard, id) = yard();
    let before = yard.driver(id).clone();
    yard.say(id, "Battery", [1.0, 0.0]);
    assert_eq!(*yard.driver(id), before);
    let state = &yard.vehicles.fleet().vehicle(id).expect("there").state;
    let pending = &state.pending_command;
    assert!(
        pending.text == "Battery" || pending.command.is_none(),
        "{pending:?}"
    );
}

/// Gives a timetable of a train with this note at its middle stop.
fn with_timetable(ware: &str, push_pull: bool, velocity: f64) -> (Yard, VehicleId) {
    let (mut yard, id) = yard();
    if push_pull {
        let train = yard.vehicles.train(id, End::Front, Couplings::COUPLER);
        let train: Vec<_> = train.into_iter().map(|(id, _)| id).collect();
        let couplings = Couplings::COUPLER.with(Couplings::CONTROL);
        yard.vehicles.fleet_mut().join_line(&train, couplings);
        yard.with(id, |driver, scene| driver.check_vehicles(scene, Orders::WAIT));
    }
    let name = |name: &str| stop(name, None, (0, 0.0), "").station;
    let timetable = Timetable {
        train: "OS 12".into(),
        from: name("Zakole"),
        to: name("Lasek"),
        stops: vec![
            stop("Zakole", None, (9, 50.0), ""),
            stop("Debowo", Some((10, 5.0)), (10, 7.0), ware),
            stop("Lasek", Some((10, 20.0)), (10, 20.0), ""),
        ],
        ..Timetable::default()
    };
    yard.tables.known.insert("os12".into(), timetable);
    yard.say(id, "Timetable:os12", [velocity, 0.0]);
    (yard, id)
}

#[test]
fn a_timetable_makes_the_orders_of_the_whole_run() {
    let (mut yard, id) = with_timetable("", false, 50.0);
    assert_eq!(orders(&yard, id), [O::PREPARE_ENGINE, O::OBEY_TRAIN, O::SHUNT]);
    let driver = yard.driver(id);
    assert_eq!(driver.assignment.list.position(), 1);
    assert_eq!(
        (
            driver.speeds.signal,
            driver.flags.stop_here,
            driver.flags.stop_closer
        ),
        (50.0, false, true)
    );
    assert_eq!(
        (driver.service.run.index, &*driver.service.next_stop),
        (1, "Zakole")
    );
    let destination = Told::Destination {
        vehicles: None,
        station: "Lasek".into(),
        train: "OS 12".into(),
    };
    assert!(yard.told().contains(&destination));
    // round the train, or into its other cab
    let (yard, id) = with_timetable("@", false, 50.0);
    let round = [
        O::PREPARE_ENGINE,
        O::OBEY_TRAIN,
        O::DISCONNECT,
        O::SHUNT,
        O::OBEY_TRAIN,
        O::SHUNT,
    ];
    assert_eq!(orders(&yard, id), round);
    let (yard, id) = with_timetable("@", true, 50.0);
    let turn = [
        O::PREPARE_ENGINE,
        O::OBEY_TRAIN,
        O::CHANGE_DIRECTION,
        O::OBEY_TRAIN,
        O::SHUNT,
    ];
    assert_eq!(orders(&yard, id), turn);
}

#[test]
fn the_speed_of_a_timetable_tells_what_to_wait_for() {
    // the speed, whether it goes, whether it waits for its signal, whether it shunts first
    for (velocity, wakes, waits, shunts) in [
        (0.0, false, true, false),
        (0.01, true, false, true),
        (0.5, true, true, false),
        (1.0, true, false, false),
        (-60.0, true, false, false),
    ] {
        let (yard, id) = with_timetable("", false, velocity);
        let driver = yard.driver(id);
        assert_eq!(
            driver.assignment.list.position(),
            usize::from(wakes),
            "{velocity}"
        );
        assert_eq!(driver.flags.stop_here, waits, "{velocity}");
        assert_eq!(orders(&yard, id)[1] == O::SHUNT, shunts, "{velocity}");
        let signal = if velocity.abs() >= 1.0 {
            velocity.abs()
        } else {
            0.0
        };
        assert_eq!(driver.speeds.signal, signal, "{velocity}");
    }
}

#[test]
fn a_timetable_which_isnt_there_is_told_and_he_only_shunts() {
    let (mut yard, id) = after("Timetable:nowhere", [50.0, 0.0]);
    assert_eq!(orders(&yard, id), [O::PREPARE_ENGINE, O::SHUNT]);
    let told = yard.told();
    let missing = |told: &Told| matches!(told, Told::TimetableUnreadable { name, .. } if name == "nowhere");
    assert!(told.iter().any(missing), "{told:?}");
    // none is no fault, and no train either
    yard.say(id, "Timetable:none", [50.0, 0.0]);
    assert_eq!(yard.driver(id).service.run.name(), "none");
    assert_eq!(yard.told(), []);
}

#[test]
fn the_overhead_line_is_read_off_a_sign() {
    let (yard, id) = after("Overhead", [2500.0, 1.0]);
    let overhead = yard.driver(id).power.overhead;
    assert_eq!((overhead.voltage, overhead.mode), (2500.0, 1.0));
}

#[test]
fn a_change_of_direction_on_top_of_something_is_taken_off_alone() {
    let (mut yard, id) = after("ShuntVelocity", [25.0, 0.0]);
    let both = O::SHUNT.with(O::CHANGE_DIRECTION);
    yard.with(id, |driver, scene| {
        driver.assignment.list.set_current(both);
        driver.next_order(scene, false);
    });
    assert_eq!(yard.driver(id).assignment.list.current(), O::SHUNT);
    assert_eq!(yard.driver(id).assignment.list.position(), 1);
    yard.with(id, |driver, scene| {
        driver.assignment.list.set_current(both);
        driver.next_order(scene, true);
    });
    // nothing comes after it: he waits
    assert_eq!(yard.driver(id).assignment.list.position(), 0);
    assert_eq!(orders(&yard, id), []);
}
