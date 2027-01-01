// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_loads.cpp
//! The load given to a vehicle, and the steps of its exchange by the commands of the scenery.

use glam::DVec3;
use rsz_core::End;
use rsz_physics::Event;
use rsz_physics::commands::WireCommand;
use rsz_physics::commands::relay::{command_left_for_driver, put_command, set_internal_command};
use rsz_physics::load::{assign_load, loading_done};
use rsz_physics::types::LoadExchange;
use rsz_physics::{Settings, VehicleCommand};
use rsz_vehicle_def::fiz::Couplings;

use crate::train::{Train, assert_near, changed, real};

fn assign(train: &mut Train, name: &str, amount: f32) -> bool {
    train.turn(0, |turn| assign_load(turn, name, amount))
}

fn kind(train: &Train) -> &str {
    train
        .state(0)
        .load
        .kind
        .as_ref()
        .map_or("", |kind| kind.name.as_str())
}

/// Whether the kind changed since the last time.
fn kind_changed(train: &mut Train) -> bool {
    let events = train.rig.fleet.take_events();
    events.iter().any(|told| told.event == Event::LoadTypeChanged)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pantographs_are_set_up_by_the_amount_of_the_pantstate_load() {
    // bit 0 raises the front pantograph, bit 1 the rear one, bit 2 turns the vehicle round first, so the bits name the
    // pantographs the other way round
    for (amount, front, rear) in [
        (0_u8, false, false),
        (1, true, false),
        (2, false, true),
        (3, true, true),
        (5, false, true),
        (6, true, false),
    ] {
        let Some(definition) = real("et42_v2/112e-a") else {
            return;
        };
        let mut train = Train::of(definition);
        assert!(assign(&mut train, "pantstate", amount.into()));
        let state = train.state(0);
        assert_eq!(state.electrics.pantograph_circuit.turned_round, amount & 4 != 0);
        assert_eq!(
            state.electrics.pantographs[End::Front].valve.enabled,
            front,
            "{amount}"
        );
        assert_eq!(
            state.electrics.pantographs[End::Rear].valve.enabled,
            rear,
            "{amount}"
        );
        // the load itself stays as it was
        assert_eq!(state.load.amount, 0.0);
    }
    // a vehicle without a current collector takes no such load
    let Some(wagon) = real("3wl_v2/3wl") else { return };
    assert!(!assign(&mut Train::of(wagon), "pantstate", 3.0));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_load_is_of_one_kind_at_a_time_up_to_the_capacity() {
    let Some(definition) = real("3wl_v2/3wl") else {
        return;
    };
    let mut train = Train::of(definition);
    let empty = train.state(0).body.mass.total;
    kind_changed(&mut train);
    assert!(assign(&mut train, "coal", 10.0));
    assert!(kind_changed(&mut train));
    assert_eq!(kind(&train), "coal");
    assert!(train.state(0).body.mass.total > empty);
    // more of the same: the amount set, not added, and no more than the vehicle takes
    assert!(assign(&mut train, "coal", 1000.0));
    assert!(!kind_changed(&mut train));
    assert_eq!(train.state(0).load.amount, train.state(0).load.capacity);
    // another kind can't be added to a load, nor can an unknown one be loaded
    assert!(!assign(&mut train, "sand", 5.0));
    assert_eq!(kind(&train), "coal");
    // emptied, with no name
    assert!(assign(&mut train, "", 0.0));
    assert!(kind_changed(&mut train));
    assert_eq!(train.state(0).load.amount, 0.0);
    assert_eq!(kind(&train), "");
    assert!(!assign(&mut train, "unknown", 5.0));
    assert!(assign(&mut train, "sand", 5.0));
}

/// A wagon with 10 t of coal which may be overloaded, as most of the game's may.
fn loaded() -> Option<Train> {
    let mut train = Train::of(changed("pkp/3wl_v2/3wl", &[("Load:", "OverLoadFactor", "1.5")])?);
    assert!(assign(&mut train, "coal", 10.0));
    Some(train)
}

/// A step of the exchange after so many seconds, with so much asked for if it is a new command.
fn exchange(train: &mut Train, asked: Option<f64>, seconds: f64, pace: f64, name: &str) -> bool {
    train.turn(0, |turn| {
        let state = turn.state_mut();
        if let Some(asked) = asked {
            state.pending_command.value1 = asked;
        }
        state.load.since_change = seconds;
        loading_done(turn, pace, name)
    })
}

fn amount(train: &Train) -> f64 {
    train.state(0).load.amount.into()
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_exchange_without_a_speed_is_done_at_once() {
    let Some(mut train) = loaded() else { return };
    assert!(exchange(&mut train, None, 0.0, 0.0, "coal"));
    assert_eq!(train.state(0).load.exchange, LoadExchange::FINISHED);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_exchange_of_no_load_or_another_one_is_done_when_it_was() {
    let Some(mut train) = loaded() else { return };
    train.vehicle_mut(0).state.load.exchange = LoadExchange::UNLOADING;
    assert!(!exchange(&mut train, None, 0.0, 1.0, ""));
    assert!(!exchange(&mut train, None, 0.0, 1.0, "sand"));
    train.vehicle_mut(0).state.load.exchange = LoadExchange::FINISHED;
    assert!(exchange(&mut train, None, 0.0, 1.0, ""));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_wagon_is_unloaded_step_by_step_and_the_name_goes_with_the_last_of_it() {
    let Some(mut train) = loaded() else { return };
    assert!(!exchange(&mut train, Some(4.0), 2.0, -1.0, "coal"));
    // as at a platform, which the sounds go by
    assert_eq!(train.state(0).load.exchange, LoadExchange::UNLOADING);
    assert_near(amount(&train), 8.0, 1e-6);
    assert_eq!(train.state(0).load.since_change, 0.0);
    // nothing done since the last step
    assert!(!exchange(&mut train, None, 0.0, -1.0, "coal"));
    assert_near(amount(&train), 8.0, 1e-6);
    assert!(exchange(&mut train, None, 2.0, -1.0, "coal"));
    assert_near(amount(&train), 6.0, 1e-6);
    assert!(exchange(&mut train, Some(100.0), 10.0, -1.0, "coal"));
    assert_eq!(amount(&train), 0.0);
    assert_eq!(kind(&train), "");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_wagon_is_loaded_step_by_step_slower_when_overloaded() {
    let Some(mut train) = loaded() else { return };
    let most = f64::from(train.state(0).load.capacity) * 2.5;
    assert!(!exchange(&mut train, Some(5.0), 2.0, 1.0, "coal"));
    assert_eq!(train.state(0).load.exchange, LoadExchange::LOADING);
    assert_near(amount(&train), 12.0, 1e-6);
    assert!(exchange(&mut train, None, 3.0, 1.0, "coal"));
    assert_near(amount(&train), 15.0, 1e-6);
    assert!(exchange(&mut train, Some(1000.0), 1000.0, 1.0, "coal"));
    assert_near(amount(&train), most, 1e-6);
    // over the vehicle's own capacity, the change goes at half the speed
    assert!(!exchange(&mut train, Some(1000.0), 4.0, -1.0, "coal"));
    assert_near(amount(&train), most - 2.0, 1e-6);
}

/// A command of the scenery given to the wagon from a place so many metres away.
fn give(train: &mut Train, text: &str, amount: f64, reach: f64, away: f64) {
    train.turn(0, |turn| {
        let place = turn.state().body.location + DVec3::X * away;
        put_command(turn, text, amount, reach, place);
    });
}

/// Whether a load goes in or out.
fn exchanging(train: &Train) -> bool {
    let exchange = train.state(0).load.exchange;
    exchange.has(LoadExchange::LOADING) || exchange.has(LoadExchange::UNLOADING)
}

/// A wagon with 10 t of coal whose load a command of the scenery moves for a second.
fn moving(command: &str) -> Option<Train> {
    let mut train = Train::of(real("3wl_v2/3wl")?);
    assert!(assign(&mut train, "coal", 10.0));
    give(&mut train, command, 1000.0, 0.0, 0.0);
    train.run(1.0);
    assert!(exchanging(&train));
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_vehicle_which_leaves_before_the_end_is_no_longer_loading() {
    for command in ["Load=coal", "UnLoad=coal"] {
        let Some(mut train) = moving(command) else { return };
        train.rig.push(20.0 / 3.6);
        train.run(0.1);
        assert!(train.state(0).body.speed > 0.1);
        assert!(train.state(0).load.exchange.is_none());
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_command_waiting_for_its_place_leaves_the_exchange_at_a_stop_alone() {
    let Some(definition) = real("3wl_v2/3wl") else {
        return;
    };
    let mut train = Train::of(definition.clone());
    assert!(assign(&mut train, "coal", 10.0));
    give(&mut train, "Load=coal", 5.0, 5.0, 100.0);
    train.command(0, VehicleCommand::UnloadStep { amount: 1.0 });
    let exchange = train.state(0).load.exchange;
    assert!(!exchange.is_none());
    train.run(0.1);
    assert_eq!(train.state(0).load.exchange, exchange);

    // one which ends on the move is told all the same
    let mut train = Train::of(definition);
    assert!(assign(&mut train, "coal", 10.0));
    give(&mut train, "Load=coal", 5.0, 5.0, 100.0);
    train.rig.push(1.0 / 3.6);
    train.command(0, VehicleCommand::FinishLoadExchange);
    train.run(0.1);
    assert!(train.state(0).body.speed > 0.1);
    assert_eq!(train.state(0).load.exchange, LoadExchange::FINISHED);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn another_command_in_the_place_of_the_loading_ends_it() {
    let another = |train: &mut Train| give(train, "SpringBrakeActivate", 0.0, 0.0, 0.0);
    let Some(mut train) = moving("Load=coal") else {
        return;
    };
    another(&mut train);
    assert!(train.state(0).load.exchange.is_none());
    // one sent along the train too
    let mut train = moving("Load=coal").unwrap();
    train.turn(0, |turn| {
        set_internal_command(turn, WireCommand::Direction, 1.0, 0.0, Couplings::CONTROL)
    });
    assert!(train.state(0).load.exchange.is_none());
    // the loading ordered again goes on
    let mut train = moving("Load=coal").unwrap();
    give(&mut train, "Load=coal", 1000.0, 0.0, 0.0);
    assert!(exchanging(&train));
    // one which has just ended is still told
    train.command(0, VehicleCommand::FinishLoadExchange);
    another(&mut train);
    assert_eq!(train.state(0).load.exchange, LoadExchange::FINISHED);
}

/// A wagon held by its brakes, asleep.
fn asleep() -> Option<Train> {
    let mut train = Train::with(Settings {
        rest_when_held: true,
        ..Settings::default()
    });
    train.add(real("3wl_v2/3wl")?, 0, Couplings::default(), 0.0);
    train.hold_pipe(0, 3.5);
    train.run(60.0);
    assert!(!train.state(0).body.awake);
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_command_wakes_a_sleeping_wagon_for_as_long_as_it_takes() {
    let Some(mut train) = asleep() else { return };
    let awake = |train: &Train| train.state(0).body.awake;
    // longer than any other command does
    let amount = 20.0 * f64::from(train.vehicle(0).definition().fiz.load.loading_speed);
    give(&mut train, "Load=coal", amount, 0.0, 0.0);
    assert!(awake(&train));
    train.run(15.0);
    assert!(awake(&train));
    assert_eq!(train.state(0).load.exchange, LoadExchange::LOADING);
    train.run(60.0);
    assert_near(self::amount(&train), amount, 0.01);
    assert!(!awake(&train));
    // done, so the same command again is another one
    give(&mut train, "Load=coal", 1.0, 0.0, 0.0);
    assert!(awake(&train));

    // one which can't begin, away from its place, doesn't keep it awake
    let mut train = asleep().unwrap();
    give(&mut train, "Load=coal", 20.0, 5.0, 100.0);
    assert!(awake(&train));
    train.run(60.0);
    assert_eq!(self::amount(&train), 0.0);
    assert!(!awake(&train));
    // sent again, it's the one which waits already; for another place it's a new one
    give(&mut train, "Load=coal", 20.0, 5.0, 100.0);
    assert!(!awake(&train));
    give(&mut train, "Load=coal", 20.0, 5.0, 0.0);
    assert!(awake(&train));

    // a text which is no command leaves it asleep
    let mut train = asleep().unwrap();
    give(&mut train, "Nothing_known", 1.0, 0.0, 0.0);
    assert!(!awake(&train));
}

/// Goes on with a driver who twice a second takes away a command the vehicle can't do. Returns how many he took.
fn with_driver(train: &mut Train, seconds: u32) -> u32 {
    let mut taken = 0;
    for _ in 0..seconds * 2 {
        train.run(0.5);
        if train.turn(0, command_left_for_driver) {
            taken += 1;
            train.command(0, VehicleCommand::ClearPendingCommand);
        }
    }
    taken
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_driver_takes_no_command_of_the_load_away_before_its_end() {
    let Some(definition) = real("3wl_v2/3wl") else {
        return;
    };
    let put_down = || Train::of(definition.clone());
    let asked = 20.0 * f64::from(definition.fiz.load.loading_speed);
    let mut train = put_down();
    give(&mut train, "Load=coal", asked, 0.0, 0.0);
    assert_eq!(with_driver(&mut train, 10), 0);
    assert_eq!(train.state(0).load.exchange, LoadExchange::LOADING);
    assert_eq!(with_driver(&mut train, 50), 0);
    assert_near(amount(&train), asked, 0.05);
    assert_eq!(train.state(0).pending_command.command, None);
    give(&mut train, "UnLoad=coal", 2.0 * asked, 0.0, 0.0);
    assert_eq!(with_driver(&mut train, 60), 0);
    assert_eq!(amount(&train), 0.0);

    // a load the vehicle doesn't take is read by him, and so is one for another place
    for (command, reach, away) in [("Load=passengers", 0.0, 0.0), ("Load=coal", 5.0, 100.0)] {
        let mut train = put_down();
        give(&mut train, command, asked, reach, away);
        assert_eq!(with_driver(&mut train, 1), 1, "{command}");
        assert_eq!(amount(&train), 0.0);
    }

    // a vehicle which leaves before the end keeps what it got, and the command is gone
    let mut train = put_down();
    give(&mut train, "Load=coal", asked, 0.0, 0.0);
    with_driver(&mut train, 5);
    let loaded = amount(&train);
    assert!(loaded > 0.0);
    train.rig.push(5.0 / 3.6);
    assert_eq!(with_driver(&mut train, 2), 1);
    assert!(!exchanging(&train));
    assert_near(amount(&train), loaded, 0.1);
}
