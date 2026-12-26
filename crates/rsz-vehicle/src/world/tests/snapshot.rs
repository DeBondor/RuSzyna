// SPDX-License-Identifier: MPL-2.0
//! The state of a world saved and put back.

use proptest::prelude::*;
use rsz_physics::VehicleCommand;
use rsz_physics::types::DerailReason;
use rsz_vehicle_def::fiz::Couplings;

use super::super::network::{Limits, TrainState, check};
use super::*;

/// Two trains which are about to meet, one vehicle derailed, one taken away, after a while.
fn busy() -> Scene {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 600.0));
    layout.plain("other", at(20.0, 0.0), at(20.0, 600.0));
    let mut scene = Scene::new(&layout);
    let coming = scene.train("coming", "line", 200.0, 3);
    scene.train("standing", "line", 300.0, 2);
    let gone = scene.put("gone", "other", 100.0);
    let derailed = scene.put("derailed", "other", 300.0);
    scene.push(&coming, 9.0);
    scene.push(&[derailed], 9.0);
    scene.run(1.0);
    scene
        .world
        .command(
            derailed,
            VehicleCommand::Derail {
                reason: DerailReason::TooFast,
            },
        )
        .expect("it can");
    assert!(scene.world.remove(&mut scene.network, gone));
    scene.run(1.0);
    scene
}

fn nothing_new(_: &Identity) -> Option<std::sync::Arc<Stock>> {
    None
}

#[test]
fn a_state_put_back_goes_on_as_the_first_one() {
    let mut scene = busy();
    let (saved, tracks, wires) = (scene.world.snapshot(), scene.network.save(), scene.wires.save());
    scene.run(12.0);
    let after = scene.world.snapshot();
    assert_ne!(after, saved);
    scene.network.restore(&tracks);
    scene.wires.restore(&wires);
    scene
        .world
        .restore(&saved, &scene.network, &mut nothing_new)
        .expect("it fits");
    assert_same(&scene.world.snapshot(), &saved);
    scene.run(12.0);
    assert_same(&scene.world.snapshot(), &after);
}

#[test]
fn it_goes_on_in_another_world_too() {
    let mut first = busy();
    let sent = postcard::to_allocvec(&first.world.snapshot()).expect("it can be written");
    let tracks = first.network.save();
    let saved: WorldSnapshot = postcard::from_bytes(&sent).expect("it can be read");
    assert_same(&saved, &first.world.snapshot());

    let mut second = busy();
    second.world.fleet_mut().set_parallel(false);
    for id in second.world.ids() {
        second.world.remove(&mut second.network, id);
    }
    second.network.restore(&tracks);
    let mut asked = Vec::new();
    let mut find = |identity: &Identity| {
        asked.push(identity.name.clone());
        (identity.folder == "test/" && identity.type_name == "wagon").then(stock)
    };
    second
        .world
        .restore(&saved, &second.network, &mut find)
        .expect("it fits");
    assert_eq!(asked.len(), 6);
    first.run(12.0);
    second.run(12.0);
    assert_same(&second.world.snapshot(), &first.world.snapshot());
    // the number of the one taken away isn't given again
    let next = second.put("next", "other", 500.0);
    assert_eq!(next, first.put("next", "other", 500.0));
    assert_eq!(next.index(), 7);
}

#[test]
fn a_world_of_nobody_keeps_its_numbers() {
    let mut scene = Scene::line(500.0);
    for id in [scene.put("one", "line", 100.0), scene.put("two", "line", 200.0)] {
        scene.world.remove(&mut scene.network, id);
    }
    let saved = scene.world.snapshot();
    let mut other = Scene::line(500.0);
    let id = other.put("three", "line", 100.0);
    other.world.remove(&mut other.network, id);
    // nobody here is of any type, so there is nothing to give the numbers to: they begin anew, but nothing breaks
    other
        .world
        .restore(&saved, &other.network, &mut nothing_new)
        .expect("it fits");
    let id = other.put("four", "line", 100.0);
    other.frame();
    assert_eq!(other.world.ids(), [id]);
}

#[test]
fn a_state_which_does_not_fit_changes_nothing() {
    let mut scene = busy();
    let saved = scene.world.snapshot();
    let mut other = Scene::line(50.0);
    other.put("wagon", "line", 40.0);
    let before = other.world.snapshot();
    let error = other
        .world
        .restore(&saved, &other.network, &mut |_| Some(stock()))
        .expect_err("no such track");
    assert_eq!(error, RestoreError::NoTrack("derailed".into()));
    let mut unknown = saved.clone();
    let identity = &mut unknown.vehicles[0].as_mut().expect("there").0;
    identity.type_name = "other".into();
    let error = scene
        .world
        .restore(&unknown, &scene.network, &mut nothing_new)
        .expect_err("no such type");
    assert_eq!(
        error,
        RestoreError::NoStock {
            name: "coming0".into(),
            type_name: "other".into()
        }
    );
    let mut short = saved.clone();
    short.vehicles.pop();
    assert!(matches!(
        scene.world.restore(&short, &scene.network, &mut nothing_new),
        Err(RestoreError::Physics(_))
    ));
    assert_same(&other.world.snapshot(), &before);
    assert_same(&scene.world.snapshot(), &saved);
}

/// The bytes with a few of them changed.
fn spoilt(bytes: &[u8], changes: &[(usize, u8)]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    for (at, value) in changes {
        let at = at % bytes.len();
        bytes[at] = *value;
    }
    bytes
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(150))]

    /// What another machine sends may be anything: it is refused, or the world goes on with it.
    #[test]
    fn a_spoilt_state_never_breaks_the_world(changes in prop::collection::vec((any::<usize>(), any::<u8>()), 1..6)) {
        let mut scene = busy();
        let bytes = postcard::to_allocvec(&scene.world.snapshot()).expect("it can be written");
        if let Ok(state) = postcard::from_bytes::<WorldSnapshot>(&spoilt(&bytes, &changes))
            && check(&state, &Limits::STATE).is_ok()
            && scene.world.restore(&state, &scene.network, &mut nothing_new).is_ok()
        {
            scene.run(0.2);
        }
    }

    #[test]
    fn a_spoilt_train_never_breaks_the_world(changes in prop::collection::vec((any::<usize>(), any::<u8>()), 1..6)) {
        let mut scene = Scene::line(500.0);
        let train = scene.train("wagon", "line", 200.0, 2);
        let state = scene.world.hand_over(train[0], &scene.network).expect("it has a state");
        let bytes = postcard::to_allocvec(&state).expect("it can be written");
        for id in &train {
            scene.world.set_replica(*id, true);
        }
        if let Ok(state) = postcard::from_bytes::<TrainState>(&spoilt(&bytes, &changes))
            && scene.world.take_over(&state, &mut scene.network).is_ok()
        {
            prop_assert!(scene.world.are_connected(train[0], train[1], Couplings::COUPLER));
            scene.run(0.2);
        }
    }

    #[test]
    fn any_values_can_be_shown(
        levels in prop::collection::vec(any::<(u8, i32)>(), 0..80),
        switched in prop::collection::vec(any::<(u16, i32)>(), 0..80),
        travelled in any::<f64>(),
        along in any::<f64>(),
    ) {
        let mut scene = Scene::line(500.0);
        let id = scene.put("wagon", "line", 200.0);
        scene.world.set_replica(id, true);
        scene.world.show_levels(id, &levels);
        scene.world.show_switched(id, &switched.iter().map(|(key, value)| (key % 100, *value)).collect::<Vec<_>>());
        let anchor = scene.world.train_place(id, &scene.network).expect("on the track");
        let shown = super::super::network::ShownPlace {
            anchor: super::super::network::TrainPlace { along, ..anchor },
            travelled,
            speed: 1.0,
            acceleration: 0.0,
        };
        scene.world.show_train(id, &shown, &mut scene.network);
        scene.run(0.2);
    }
}

#[test]
fn a_state_from_before_a_vehicle_had_wipers_gives_it_wipers() {
    let mut scene = Scene::line(500.0);
    let id = scene.put_with("wagon", "line", 100.0, |placing| {
        let mut stock = (*placing.stock).clone();
        stock.parts.wipers = 2;
        placing.stock = std::sync::Arc::new(stock);
    });
    scene
        .world
        .fleet
        .vehicle_mut(id)
        .expect("there")
        .state
        .cab
        .wipers
        .arms
        .clear();
    let saved = scene.world.snapshot();
    scene
        .world
        .restore(&saved, &scene.network, &mut nothing_new)
        .expect("it fits");
    assert_eq!(scene.state(id).cab.wipers.arms.len(), 2);
}
