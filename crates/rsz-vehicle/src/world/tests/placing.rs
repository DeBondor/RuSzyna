// SPDX-License-Identifier: MPL-2.0
use std::sync::Arc;

use rsz_physics::types::LampSet;
use rsz_scenery::{Name, Node, Trainset};
use rsz_track::Effect;
use rsz_vehicle_def::fiz::Couplings;

use super::super::placing::{Placing, PlacingError, Seat};
use super::*;
use crate::num::near_eps;

#[test]
fn a_vehicle_stands_where_it_is_put() {
    let mut scene = Scene::line(500.0);
    let id = scene.put("wagon", "line", 100.0);
    let middle = 100.0 - 0.5 * length();
    let place = scene.place(id);
    assert!(near_eps(place.z, middle, 0.001), "{place}");
    let vehicle = scene.world.vehicle(id).expect("there");
    assert_eq!(vehicle.state.frame.front, DVec3::Z);
    assert!(near_eps(vehicle.end(End::Front).z, 100.0, 0.001));
    assert_eq!(vehicle.track(), scene.network.find("line"));
    assert_eq!(
        scene.network.state(vehicle.track().expect("on it")).vehicles,
        [id]
    );
    let half = 0.5 * vehicle.state.axle_distance;
    assert!(near_eps(
        vehicle.axles()[0].placement().position.z,
        middle + half,
        0.001
    ));
    assert_eq!((vehicle.name(), scene.world.find("wagon")), ("wagon", Some(id)));
    // the physics knows it too
    assert_eq!(scene.state(id).body.location, place);
}

#[test]
fn a_vehicle_has_the_wipers_of_its_model() {
    let mut scene = Scene::line(500.0);
    let id = scene.put_with("wagon", "line", 100.0, |placing| {
        let mut stock = (*placing.stock).clone();
        stock.parts.wipers = 3;
        placing.stock = Arc::new(stock);
    });
    assert_eq!(scene.state(id).cab.wipers.arms.len(), 3);
}

#[test]
fn a_turned_vehicle_looks_back() {
    let mut scene = Scene::line(500.0);
    let id = scene.put_with("wagon", "line", 100.0, |placing| placing.turned = true);
    assert!(near_eps(scene.place(id).z, 100.0 - 0.5 * length(), 0.001));
    let vehicle = scene.world.vehicle(id).expect("there");
    assert!((vehicle.state.frame.front + DVec3::Z).length() < 1e-9);
    assert!(near_eps(vehicle.end(End::Rear).z, 100.0, 0.001));
    assert_eq!((vehicle.state.along, vehicle.rearward()), (false, End::Front));
}

#[test]
fn a_vehicle_put_past_the_end_of_a_track_is_on_the_next_one_without_its_events() {
    let mut layout = Layout::default();
    layout.plain("first", at(0.0, 0.0), at(0.0, 100.0));
    layout.events = vec!["standing", "leaving"];
    let track = layout.plain("second", at(0.0, 100.0), at(0.0, 300.0));
    track.events.any = ["standing", "leaving", "leaving"].map(|name| vec![Name::from(name)]);
    let mut scene = Scene::new(&layout);
    let id = scene.put("wagon", "first", 150.0);
    assert_eq!(
        scene.world.vehicle(id).expect("there").track(),
        scene.network.find("second")
    );
    // what waits for a vehicle standing there comes with the first frame, but it has gone over nothing
    let events: Vec<_> = scene
        .frame()
        .effects
        .into_iter()
        .filter(|effect| !matches!(effect, Effect::Section { .. }))
        .collect();
    let standing = |effect: &Effect| {
        matches!(
            effect,
            Effect::Event {
                event: rsz_core::EventId(0),
                ..
            }
        )
    };
    assert!(!events.is_empty() && events.iter().all(standing), "{events:?}");
}

/// `TIsolated::Modify`, as the scenery puts its vehicles down after the events were bound: a script which counts what comes into a
/// section and what leaves it (`sm42_coaches_td_portal_isolated`) counts those standing there from the start.
#[test]
fn vehicles_put_into_a_section_take_it_as_those_running_in_do() {
    let mut layout = Layout {
        events: vec!["it:busy", "it:free", "it:inc", "it:dec"],
        ..Layout::default()
    };
    layout.plain("outside", at(0.0, 0.0), at(0.0, 100.0));
    layout.plain("line", at(0.0, 100.0), at(0.0, 400.0)).sections = vec!["it".into()];
    let mut scene = Scene::new(&layout);
    scene.put("first", "outside", 200.0);
    scene.put("second", "line", 200.0);
    let events: Vec<u32> = scene
        .frame()
        .effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Event { event, .. } => Some(event.0),
            _ => None,
        })
        .collect();
    // it is taken by the first of the four axles
    assert_eq!(events, [0, 2, 2, 2, 2]);
}

#[test]
fn what_has_no_place_is_refused() {
    let mut scene = Scene::line(100.0);
    let track = scene.network.find("line").expect("there");
    let mut place = |placing: Placing| scene.world.place(&mut scene.network, &placing);
    let beyond = Placing::new("lost", stock(), rsz_core::TrackId(7), 0.0);
    assert_eq!(place(beyond), Err(PlacingError::NoTrack("7".into())));
    let nowhere = Placing::new("lost", stock(), track, f64::NAN);
    assert_eq!(place(nowhere), Err(PlacingError::NoPlace("lost".into())));
    // two of one name, and two without any, are there both, each with dice of its own
    let ids = ["same", "same", "", ""]
        .map(|name| place(Placing::new(name, stock(), track, 50.0)).expect("a place"));
    let mut names: Vec<_> = ids
        .map(|id| scene.world.fleet().vehicle(id).expect("there").name().to_owned())
        .into();
    names.dedup();
    assert_eq!(names.len(), 4);
    assert_eq!(scene.world.find("same"), Some(ids[0]));
}

/// A trainset of so many wagons on the track `line`.
fn trainset(offset: f32, count: usize) -> Trainset {
    let vehicle = |number: usize| rsz_scenery::Vehicle {
        node: Node {
            name: Some(Name::from(format!("wagon{number}").as_str())),
            ..Node::default()
        },
        folder: Name::from("test"),
        skin: None,
        definition: Name::from("wagon"),
        own_track: None,
        offset: 0.0,
        turned: false,
        driver: Name::from("nobody"),
        coupling: if number + 1 < count { 3 } else { 0 },
        parameters: None,
        load: None,
        destination: None,
        at: (Name::from("layout.scm"), 1),
    };
    Trainset {
        name: Name::from("timetable"),
        track: Name::from("line"),
        offset,
        vehicles: (0..count).map(vehicle).collect(),
        ..Trainset::default()
    }
}

#[test]
fn a_trainset_goes_down_coupled_with_the_mark_of_its_end() {
    let mut scene = Scene::line(500.0);
    let mut set = trainset(200.0, 3);
    set.vehicles[0].driver = Name::from("headdriver");
    set.velocity = 20.0;
    let placed = scene
        .world
        .place_trainset(&mut scene.network, &set, &mut |_| Some(stock()), &mut |_| None);
    assert_eq!(placed.errors, []);
    let [first, second, third] = placed.vehicles[..] else {
        panic!("{placed:?}")
    };
    let order = placed.order.expect("it has a driver");
    assert_eq!(
        (order.driver, &*order.timetable, order.velocity),
        (first, "timetable", 20.0)
    );
    for (id, number) in [(first, 0.5), (second, 1.5), (third, 2.5)] {
        assert!(
            near_eps(scene.place(id).z, 200.0 - number * length(), 0.01),
            "{id:?}"
        );
        assert!(near_eps(scene.state(id).body.velocity, 20.0 / 3.6, 1e-9));
    }
    let coupler = &scene.state(second).couplers;
    // and by what makes a unit of them, as their couplers have it
    assert_eq!(
        coupler[End::Front].couplings,
        Couplings(3).with(Couplings::PERMANENT)
    );
    assert_eq!(
        coupler[End::Front].coupled.map(|coupled| coupled.vehicle),
        Some(first)
    );
    assert_eq!(
        coupler[End::Rear].coupled.map(|coupled| coupled.vehicle),
        Some(third)
    );
    assert_eq!(scene.state(third).couplers[End::Rear].coupled, None);
    assert!(scene.state(third).electrics.lights.lit[End::Rear] != LampSet::NONE);
    // crews and the ways of the train
    let world = &scene.world;
    assert_eq!(world.next(first, Couplings::COUPLER), Some(second));
    assert_eq!(world.previous(first, Couplings::COUPLER), None);
    let train: Vec<_> = world
        .train(second, End::Front, Couplings::COUPLER)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(train, [first, second, third]);
    assert!(
        world
            .vehicle(first)
            .expect("there")
            .state
            .crew
            .as_ref()
            .is_some_and(|crew| crew.primary && !crew.person)
    );
}

#[test]
fn a_trainset_with_two_drivers_is_driven_from_the_end_which_goes_ahead() {
    // the cabs of the two drivers, the speed [km/h], placed as reversed, and which of them drives
    for (cabs, velocity, reversed, leads) in [
        (["headdriver", "headdriver"], 0.0, false, 0),
        (["headdriver", "reardriver"], 0.0, false, 0),
        (["headdriver", "reardriver"], -30.0, false, 2),
        (["reardriver", "reardriver"], 30.0, false, 2),
        (["headdriver", "reardriver"], 30.0, true, 2),
    ] {
        let mut scene = Scene::line(500.0);
        let mut set = trainset(200.0, 3);
        (set.vehicles[0].driver, set.vehicles[2].driver) = (Name::from(cabs[0]), Name::from(cabs[1]));
        (set.velocity, set.reversed) = (velocity, reversed);
        let placed =
            scene
                .world
                .place_trainset(&mut scene.network, &set, &mut |_| Some(stock()), &mut |_| None);
        let leading = placed.vehicles[leads];
        assert_eq!(placed.order.map(|order| order.driver), Some(leading), "{cabs:?}");
        let primary: Vec<_> = [0, 2]
            .map(|place| {
                let vehicle = scene.world.vehicle(placed.vehicles[place]).expect("there");
                vehicle.state.crew.as_ref().is_some_and(|crew| crew.primary)
            })
            .to_vec();
        assert_eq!(primary, [leads == 0, leads == 2], "{cabs:?}");
        let other = scene.state(placed.vehicles[2 - leads]);
        assert_eq!(other.air.brakes.levers.independent, 0.0);
    }
}

#[test]
fn a_reversed_trainset_starts_with_its_tail() {
    let mut scene = Scene::line(500.0);
    let mut set = trainset(100.0, 2);
    set.reversed = true;
    let placed = scene
        .world
        .place_trainset(&mut scene.network, &set, &mut |_| Some(stock()), &mut |_| None);
    let [first, second] = placed.vehicles[..] else {
        panic!("{placed:?}")
    };
    assert!(near_eps(scene.place(first).z, 100.0 + 0.5 * length(), 0.01));
    assert!(near_eps(scene.place(second).z, 100.0 + 1.5 * length(), 0.01));
    assert_eq!(scene.world.next(second, Couplings::COUPLER), Some(first));
}

#[test]
fn an_unknown_type_leaves_a_gap_out_and_an_unknown_track_the_train() {
    let mut scene = Scene::line(500.0);
    let set = trainset(200.0, 3);
    let mut known =
        |vehicle: &rsz_scenery::Vehicle| (vehicle.node.name.as_deref() != Some("wagon1")).then(stock);
    let placed = scene
        .world
        .place_trainset(&mut scene.network, &set, &mut known, &mut |_| None);
    let [first, third] = placed.vehicles[..] else {
        panic!("{placed:?}")
    };
    assert!(scene.world.fleet().are_coupled(first, third));
    let mut elsewhere = trainset(0.0, 1);
    elsewhere.track = Name::from("elsewhere");
    let placed = scene.world.place_trainset(
        &mut scene.network,
        &elsewhere,
        &mut |_| Some(stock()),
        &mut |_| None,
    );
    assert_eq!(placed.errors, [PlacingError::NoTrack("elsewhere".into())]);
}

#[test]
fn vehicles_put_into_each_other_are_moved_apart() {
    let mut scene = Scene::line(500.0);
    let first = scene.put("first", "line", 200.0);
    let second = scene.put("second", "line", 200.0 - length() + 2.0);
    scene
        .world
        .attach_next(first, second, Couplings::COUPLER, &mut scene.network);
    let gap = scene.place(first).z - scene.place(second).z - length();
    assert!(gap.abs() < 0.002, "{gap}");
}

#[test]
fn a_vehicle_with_a_driver_stands_braked_and_a_dead_one_has_nobody() {
    use rsz_vehicle_def::fiz::{HandleKind, LocalBrakeKind};

    let mut scene = Scene::line(500.0);
    let mut put = |name: &str, offset: f64, seat: Seat, velocity: f64, parameters: &str| {
        scene.put_with(name, "line", offset, |placing| {
            (placing.velocity, placing.seat) = (velocity, seat);
            placing.parameters = parameters.into();
            placing.stock = stock_with(|fiz| {
                fiz.brakes.local = LocalBrakeKind::Pneumatic;
                fiz.brakes.handle = HandleKind::FV4a;
                fiz.brakes.handle_positions = 6;
            });
        })
    };
    let manned = put("engine", 400.0, Seat::HeadCab, 0.1, "");
    let running = put("running", 300.0, Seat::RearCab, 20.0, "");
    let second = put("second", 200.0, Seat::Nobody, 0.1, "");
    let dead = put("dead", 100.0, Seat::HeadCab, 0.1, "H");
    let levers = |id| {
        let levers = &scene.state(id).air.brakes.levers;
        (levers.handle, levers.handle_smooth, levers.independent > 0.9)
    };
    // the driver's valve at the running position, held by the brake of the engine while it waits
    assert_eq!(levers(manned), (0, 0.0, true));
    assert_eq!(levers(running), (0, 0.0, false));
    // cut off with nobody at it
    assert_eq!(levers(second), (-2, -2.0, false));
    assert_eq!(levers(dead), (-2, -2.0, false));
    assert!(scene.world.has_driver(manned) && scene.world.has_driver(running));
    assert!(!scene.world.has_driver(second) && !scene.world.has_driver(dead));
}

#[test]
fn a_vehicle_taken_away_leaves_its_track_its_neighbours_and_its_number() {
    let mut scene = Scene::line(500.0);
    let train = scene.train("wagon", "line", 200.0, 3);
    assert!(scene.world.remove(&mut scene.network, train[1]));
    assert!(!scene.world.remove(&mut scene.network, train[1]));
    let track = scene.network.find("line").expect("there");
    assert_eq!(scene.network.state(track).vehicles, [train[0], train[2]]);
    assert_eq!(scene.state(train[0]).couplers[End::Rear].coupled, None);
    let report = scene.frame();
    assert_eq!((report.removed, report.trains_changed), (vec![train[1]], true));
    let next = scene.put("another", "line", 400.0);
    assert_eq!(next, VehicleId(3));
    assert_eq!(scene.world.ids(), [train[0], train[2], next]);
    assert!(scene.world.vehicle(train[1]).is_none());
}

#[test]
fn a_whole_train_can_be_put_elsewhere() {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 500.0));
    layout.plain("other", at(50.0, 0.0), at(50.0, 500.0));
    let mut scene = Scene::new(&layout);
    let id = scene.put("wagon", "line", 200.0);
    let other = scene.network.find("other").expect("there");
    assert!(scene.world.move_to(&mut scene.network, id, other, 300.0, true));
    let place = scene.place(id);
    assert!(near_eps(place.x, 50.0, 1e-9) && near_eps(place.z, 300.0 - 0.5 * length(), 0.001));
    let line = scene.network.find("line").expect("there");
    assert!(scene.network.is_empty(line) && !scene.network.is_empty(other));
    assert!(
        !scene
            .world
            .move_to(&mut scene.network, id, rsz_core::TrackId(99), 0.0, false)
    );
}
