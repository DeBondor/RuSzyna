// SPDX-License-Identifier: MPL-2.0
//! Whole trains: their lamps, the work at their couplers, their loads, and the portals they leave by.

use std::sync::Arc;

use rsz_core::ByEnd;
use rsz_physics::types::{LampSet, Side};
use rsz_vehicle_def::fiz::{AcceptedLoad, CouplerKind, Couplings, DoorControl, LightsPreset};

use super::*;
use crate::load::{Platforms, Stop};
use crate::num::near_eps;

/// Everything but the unit's own joint.
const ALL: Couplings = Couplings(0x7f);

/// A wagon with a cab whose selector has a position for a train.
fn driven() -> Arc<Stock> {
    stock_with(|fiz| {
        fiz.lights.presets = vec![
            LightsPreset {
                front: 0,
                rear: 0,
                cab_light: None,
            },
            LightsPreset {
                front: 0b1_0101,
                rear: 0b10_0010,
                cab_light: None,
            },
        ];
        fiz.lights.preset_positions = 2;
    })
}

#[test]
fn the_selector_lights_the_ends_of_the_whole_train() {
    let mut scene = Scene::line(500.0);
    let ids: Vec<_> = (0..3)
        .map(|number| {
            scene.put_with(
                &format!("unit{number}"),
                "line",
                300.0 - f64::from(number) * length(),
                |placing| {
                    placing.stock = driven();
                    // the middle one looks back
                    placing.turned = number == 1;
                },
            )
        })
        .collect();
    for pair in ids.windows(2) {
        scene.world.attach_next(pair[0], pair[1], ALL, &mut scene.network);
    }
    let body = scene.world.fleet_mut().vehicle_mut(ids[0]).expect("there");
    (body.state.cab.occupied, body.state.cab.active) = (1, 1);
    body.state.electrics.lights.position = 2;
    scene.world.set_lamps(ids[0]);
    let lit = |scene: &Scene| {
        ids.iter()
            .map(|id| scene.state(*id).electrics.lights.lit.0)
            .collect::<Vec<_>>()
    };
    let (head, tail, none) = (LampSet(0b1_0101), LampSet(0b10_0010), LampSet::NONE);
    assert_eq!(lit(&scene), [[head, none], [none, none], [none, tail]]);

    // driven from its rear cab the head is the same end of the train: the lights go round with the direction of the driver
    let body = scene.world.fleet_mut().vehicle_mut(ids[0]).expect("there");
    (body.state.cab.occupied, body.state.cab.active) = (-1, -1);
    scene.world.set_lamps(ids[0]);
    assert_eq!(lit(&scene), [[tail, none], [none, none], [none, head]]);

    // one vehicle by itself
    scene.world.light_ends(ids[1], None, Some(LampSet::END_BOARDS));
    assert_eq!(lit(&scene)[1], [LampSet::END_BOARDS, none]);

    // lamps picked one by one are lit at the coupled ends too
    let picked = ByEnd([LampSet::HEADLIGHT_LEFT, LampSet::RED_LEFT]);
    assert!(scene.world.set_custom_lamps(ids[0], picked));
    assert!(!scene.world.set_custom_lamps(VehicleId(99), picked));
    let body = scene.world.fleet_mut().vehicle_mut(ids[0]).expect("there");
    (body.state.cab.occupied, body.state.cab.active) = (1, 1);
    body.state.electrics.lights.position = crate::lights::CUSTOM_POSITION;
    scene.world.set_lamps(ids[0]);
    assert_eq!(lit(&scene)[0], picked.0);
}

#[test]
fn an_adapter_needs_room_and_a_screw_coupler() {
    let mut scene = Scene::line(500.0);
    let automatic = stock_with(|fiz| {
        for coupler in &mut fiz.couplers.0 {
            coupler.kind = CouplerKind::Automatic;
        }
    });
    let first = scene.put("screw", "line", 300.0);
    let second = scene.put_with("automatic", "line", 300.0 - length() - 0.4, |placing| {
        placing.stock = automatic.clone()
    });
    scene.frame();
    let world = &mut scene.world;
    assert_eq!(
        world.attach_adapter(second, End::Front, false),
        Err(CouplingError::NoAdapterNeeded)
    );
    assert_eq!(
        world.attach_adapter(first, End::Front, false),
        Err(CouplingError::NobodyThere)
    );
    // half a metre beside its length
    assert_eq!(
        world.attach_adapter(first, End::Rear, false),
        Err(CouplingError::NoRoom)
    );
    assert_eq!(
        world.remove_adapter(first, End::Rear),
        Err(CouplingError::NoAdapter)
    );

    let track = scene.network.find("line").expect("there");
    scene
        .world
        .move_to(&mut scene.network, second, track, 300.0 - length() - 0.7, false);
    scene.frame();
    assert_eq!(
        scene.world.couple(first, End::Rear),
        Err(CouplingError::NothingToJoin)
    );
    scene
        .world
        .use_adapter(first, End::Rear, UsedAdapter::Attach)
        .expect("there is room");
    let (model, place) = scene.world.adapter(first, End::Rear).expect("on it");
    assert_eq!(model, "tabor/polsprzeg");
    let (height, along) = (0.18 + 0.95, 300.0 - length() - 0.085);
    assert!(
        near_eps(place.y, height, 1e-3) && near_eps(place.z, along, 1e-3),
        "{place}"
    );
    // the gap is shorter by it
    scene.frame();
    let gap = scene.state(first).neighbours[End::Rear].expect("there").distance;
    assert!(near_eps(f64::from(gap), 0.7 - 0.085, 0.01), "{gap}");

    // coupled through it, it is uncoupled before the adapter comes off
    scene
        .world
        .move_to(&mut scene.network, second, track, 300.0 - length() - 0.085, false);
    scene.frame();
    assert_eq!(scene.world.couple(first, End::Rear), Ok(Couplings::COUPLER));
    scene
        .world
        .use_adapter(first, End::Rear, UsedAdapter::Remove)
        .expect("it comes off");
    assert!(!scene.world.same_train(first, second));
    assert!(scene.world.adapter(first, End::Rear).is_none());
}

/// A carriage for 100 passengers, who open its doors themselves.
fn carriage() -> Arc<Stock> {
    stock_with(|fiz| {
        fiz.load.accepted = vec![AcceptedLoad {
            name: "passengers".into(),
            min_offset: 0.0,
        }];
        fiz.load.max = 100.0;
        (fiz.load.loading_speed, fiz.load.unloading_speed) = (5.0, 5.0);
        fiz.doors.open_control = DoorControl::Passenger;
        fiz.doors.close_control = DoorControl::Passenger;
    })
}

#[test]
fn passengers_go_in_and_out_on_the_side_of_the_platform() {
    let mut scene = Scene::line(500.0);
    let ids: Vec<_> = (0..2)
        .map(|number| {
            scene.put_with(
                &format!("carriage{number}"),
                "line",
                300.0 - f64::from(number) * length(),
                |placing| {
                    placing.stock = carriage();
                    (placing.load, placing.load_amount) = ("passengers".into(), 40.0);
                    placing.turned = number == 1;
                },
            )
        })
        .collect();
    scene.world.attach_next(ids[0], ids[1], ALL, &mut scene.network);
    let left = Platforms {
        left: true,
        right: false,
    };
    let last = Stop {
        last: true,
        platforms: left,
        ..Stop::default()
    };
    let time = scene.world.arrive_at_stop(ids[0], last);
    assert!(near_eps(f64::from(time), 8.0, 1e-3), "{time}");
    assert_eq!(time, scene.world.train_exchange_time(ids[1]));
    scene.run(4.0);
    // the platform is on the right of the one which is turned round
    assert!(
        scene.world.doors(ids[0], Side::Left).openness > 0.99
            && scene.world.doors(ids[0], Side::Right).openness == 0.0
    );
    assert!(
        scene.world.doors(ids[1], Side::Right).openness > 0.99
            && scene.world.doors(ids[1], Side::Left).openness == 0.0
    );
    let there = scene.state(ids[0]).load.amount;
    assert!(there < 40.0 && there > 10.0, "{there}");
    scene.run(12.0);
    for id in &ids {
        assert_eq!(
            (scene.state(*id).load.amount, scene.world.exchange_time(*id)),
            (0.0, 0.0)
        );
        assert_eq!(scene.world.doors(*id, Side::Left).openness, 0.0);
    }
    // what makes no sense is refused
    assert!(!scene.world.exchange_load(ids[0], f32::NAN, 1.0, left));
    assert!(!scene.world.exchange_load(ids[0], -1.0, 1.0, left));
    assert!(scene.world.exchange_load(ids[0], 0.0, 10.0, left));
    scene.run(10.0);
    assert_eq!(scene.state(ids[0]).load.amount, 10.0);
}

#[test]
fn a_train_which_comes_into_a_portal_is_gone() {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 300.0));
    // a free end behind it makes it one
    layout.plain("*portal", at(0.0, 400.0), at(0.0, 300.0));
    let mut scene = Scene::new(&layout);
    let staying = scene.put("staying", "line", 100.0);
    let train = scene.train("wagon", "line", 280.0, 3);
    scene.push(&train, 10.0);
    let report = scene.run(5.0);
    assert_eq!(report.removed.len(), 3, "{:?}", report.removed);
    assert!(train.iter().all(|id| report.removed.contains(id)));
    assert_eq!(scene.world.ids(), [staying]);
    let line = scene.network.find("line").expect("there");
    assert_eq!(scene.network.state(line).vehicles, [staying]);
}

#[test]
fn a_driver_takes_and_leaves_his_train() {
    let mut scene = Scene::line(500.0);
    let train = scene.train("wagon", "line", 300.0, 3);
    scene.world.set_crew(
        train[2],
        Some(Crew {
            primary: true,
            ..Crew::default()
        }),
    );
    let took = scene.world.take_train(train[2], End::Rear);
    assert_eq!(took, [train[2], train[1], train[0]]);
    assert!(
        train
            .iter()
            .all(|id| scene.world.driver_in_charge(*id) == Some(train[2]))
    );
    // the head is at the rear of his vehicle
    assert!(
        train
            .iter()
            .all(|id| !scene.world.vehicle(*id).expect("there").state.along)
    );
    // parted from him nobody leads the first one
    scene.world.uncouple(train[0], End::Rear).expect("they stand");
    assert_eq!(scene.world.driver_in_charge(train[0]), None);
    scene.world.take_train(train[2], End::Rear);
    scene.world.leave_train(train[2]);
    assert!(scene.world.driver_in_charge(train[1]).is_none());
}

#[test]
fn the_trains_of_persons_and_those_they_close_in_on_have_physical_couplers() {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 3000.0));
    let physics = rsz_physics::Settings {
        couplers: rsz_physics::settings::CouplerModel::Marked,
        ..Default::default()
    };
    let mut scene = Scene::with(&layout, physics, Settings::default());
    let mine = scene.train("mine", "line", 100.0, 2);
    let met = scene.train("met", "line", 100.0 + 2.0 * length() + 20.0, 2);
    let other = scene.train("other", "line", 2000.0, 1);
    let physical = |scene: &Scene, train: &[VehicleId]| -> Vec<bool> {
        let of = |id: &VehicleId| scene.state(*id).body.coupler_physics;
        train.iter().map(of).collect()
    };
    let put = |scene: &mut Scene, train: &[VehicleId], mut offset: f64| {
        let line = scene.network.find("line").expect("there");
        for id in train {
            assert!(scene.world.move_to(&mut scene.network, *id, line, offset, false));
            offset -= length();
        }
        scene.frame();
        scene.frame();
    };
    scene.world.watch_trains(vec![mine[1]]);
    scene.frame();
    scene.frame();
    assert_eq!(physical(&scene, &mine), [true, true]);
    assert_eq!(physical(&scene, &met), [true, true]);
    assert_eq!(physical(&scene, &other), [false]);
    // once taken in it stays so till it's far away
    put(&mut scene, &met, 550.0);
    assert_eq!(physical(&scene, &met), [true, true]);
    put(&mut scene, &met, 700.0);
    assert_eq!(physical(&scene, &met), [false, false]);
    // nobody drives any more
    scene.world.watch_trains(Vec::new());
    scene.frame();
    assert_eq!(physical(&scene, &mine), [false, false]);
}
