// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_loads.cpp
//! The load given to a vehicle, and the steps of its exchange by the commands of the scenery.

use rsz_core::End;
use rsz_physics::Event;
use rsz_physics::load::{assign_load, loading_done};
use rsz_physics::types::LoadExchange;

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
    // 2 of the original
    assert_eq!(train.state(0).load.exchange, LoadExchange(2));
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
    assert_eq!(train.state(0).load.exchange, LoadExchange(1));
    assert_near(amount(&train), 12.0, 1e-6);
    assert!(exchange(&mut train, None, 3.0, 1.0, "coal"));
    assert_near(amount(&train), 15.0, 1e-6);
    assert!(exchange(&mut train, Some(1000.0), 1000.0, 1.0, "coal"));
    assert_near(amount(&train), most, 1e-6);
    // over the vehicle's own capacity, the change goes at half the speed
    assert!(!exchange(&mut train, Some(1000.0), 4.0, -1.0, "coal"));
    assert_near(amount(&train), most - 2.0, 1e-6);
}
