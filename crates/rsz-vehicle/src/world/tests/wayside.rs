// SPDX-License-Identifier: MPL-2.0
//! The antennas of the train protection over the points of a line, and the radio block centre.

use rsz_core::EventId;
use rsz_core::glam::DVec3;
use rsz_protection::etcs::{EtcsLevel, EtcsMode, EtcsOnboard, TrainData};
use rsz_track::wayside::{Facing, NoSigns, Signs, Told, TrackPoint, TrackPoints};
use rsz_track::{Described, Effect};

use super::*;
use crate::world::network::ShownPlace;

/// A line of 400 m with these points, and a wagon with the cab signal, its magnet 2 m from its end, its middle at 23 m.
fn with_points(points: Vec<TrackPoint>, cab: i32) -> (Scene, VehicleId) {
    let mut layout = Layout {
        events: vec!["any", "along", "against"],
        ..Layout::default()
    };
    layout.plain("line", at(0.0, 0.0), at(0.0, 400.0));
    let mut scene = Scene::new(&layout);
    let told = rsz_text::Diagnostics::default();
    let points = points.into_iter().map(|point| Described::new("point", point));
    scene.points = TrackPoints::new(&scene.network, points, &layout, &told);
    assert!(told.is_empty(), "{:?}", told.list());
    let id = scene.put_with("wagon", "line", 30.0, |placing| {
        placing.stock = stock_with(|fiz| {
            let security = &mut fiz.control.security;
            (security.cab_signal, security.magnet_location) = (true, 2.0);
            fiz.power.battery_voltage = 110.0;
        });
    });
    occupy(&mut scene, id, cab);
    (scene, id)
}

fn occupy(scene: &mut Scene, id: VehicleId, cab: i32) {
    let body = scene.world.fleet.vehicle_mut(id).expect("there");
    body.state.cab.occupied = cab;
}

fn point(z: f64) -> TrackPoint {
    TrackPoint {
        position: DVec3::new(0.0, 0.18, z),
        event: Some("any".into()),
        event_along: Some("along".into()),
        event_against: Some("against".into()),
        ..TrackPoint::default()
    }
}

/// Goes along at a speed \[m/s\], and gives the events with the places of its middle they came at.
fn events(scene: &mut Scene, id: VehicleId, velocity: f64, time: f64) -> Vec<(EventId, f64)> {
    let mut events = Vec::new();
    for _ in 0..(time / 0.02) as usize {
        scene.push(&[id], velocity);
        for effect in scene.frame().effects {
            if let Effect::Event { event, vehicle, .. } = effect {
                assert_eq!(vehicle, Some(id));
                events.push((event, scene.place(id).z));
            }
        }
    }
    events
}

#[track_caller]
fn assert_events(found: &[(EventId, f64)], expected: &[(u32, f64)]) {
    let fits = found
        .iter()
        .zip(expected)
        .all(|((event, z), (number, place))| *event == EventId(*number) && (z - place).abs() < 0.25);
    assert!(fits && found.len() == expected.len(), "{found:?}");
}

#[test]
fn the_antenna_of_the_cab_with_the_driver_sets_off_the_events_of_a_point() {
    let (mut scene, id) = with_points(vec![point(60.0)], 1);
    // 5 m ahead of the middle, and on the way back it is there still
    let there = events(&mut scene, id, 10.0, 6.0);
    assert_events(&there, &[(0, 55.0), (1, 55.0)]);
    let back = events(&mut scene, id, -10.0, 6.0);
    assert_events(&back, &[(0, 55.0), (2, 55.0)]);

    // from the rear cab the other one reads, 5 m behind
    let (mut scene, id) = with_points(vec![point(60.0)], -1);
    let there = events(&mut scene, id, 10.0, 6.0);
    assert_events(&there, &[(0, 65.0), (1, 65.0)]);

    // with nobody in a cab nothing reads
    let (mut scene, id) = with_points(vec![point(60.0)], 0);
    assert_events(&events(&mut scene, id, 10.0, 6.0), &[]);
}

#[test]
fn events_may_be_only_for_a_train_which_has_read_the_point() {
    let only_read = |facing| TrackPoint {
        event_if_read: true,
        event_along: None,
        event_against: None,
        facing,
        ..point(60.0)
    };
    for (facing, read) in [(Facing::Both, 1), (Facing::Along, 1), (Facing::Against, 0)] {
        let (mut scene, id) = with_points(vec![only_read(facing)], 1);
        let found = events(&mut scene, id, 10.0, 6.0);
        assert_events(&found, &[(0, 55.0)][..read]);
    }
    // the events of a point which isn't read run too, unless they mustn't
    let (mut scene, id) = with_points(
        vec![TrackPoint {
            facing: Facing::Against,
            ..point(60.0)
        }],
        1,
    );
    assert_events(&events(&mut scene, id, 10.0, 6.0), &[(0, 55.0), (1, 55.0)]);
}

#[test]
fn a_point_sets_off_the_cab_signal_and_only_in_a_vehicle_which_has_it() {
    for (points, lit) in [(vec![point(60.0)], true), (vec![point(300.0)], false)] {
        let (mut scene, id) = with_points(points, 1);
        let body = scene.world.fleet.vehicle_mut(id).expect("there");
        body.state.electrics.low_voltage.battery_on = true;
        body.state.security.protection.security.set_enabled(true);
        events(&mut scene, id, 10.0, 1.0);
        // it lights up as the battery is switched on
        let body = scene.world.fleet.vehicle_mut(id).expect("there");
        assert!(body.state.security.protection.security.is_cab_signal_lit());
        body.state.security.protection.security.reset();
        events(&mut scene, id, 10.0, 2.0);
        let is_lit = |scene: &Scene| scene.state(id).security.protection.security.is_cab_signal_lit();
        assert!(!is_lit(&scene) && scene.place(id).z < 54.0);
        events(&mut scene, id, 10.0, 0.5);
        assert_eq!(is_lit(&scene), lit);
    }

    // one without the cab signal goes over it and has no antennas at all
    let (mut scene, _) = with_points(vec![point(200.0)], 0);
    let bare = scene.put("bare", "line", 250.0);
    occupy(&mut scene, bare, 1);
    scene.world.vehicle_mut(bare).expect("there").state.unread = 5.0;
    scene.push(&[bare], -10.0);
    let effects = scene.run(20.0).effects;
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Event { vehicle, .. } if *vehicle == Some(bare)))
    );
    let state = &scene.world.vehicle(bare).expect("there").state;
    assert_eq!(state.antennas, Default::default());
    assert_eq!(state.unread, 0.0);
}

#[test]
fn a_vehicle_put_elsewhere_reads_nothing_on_the_way() {
    let (mut scene, id) = with_points(vec![point(60.0), point(300.0)], 1);
    assert_events(&events(&mut scene, id, 10.0, 1.0), &[]);
    let line = scene.network.find("line").expect("there");
    assert!(scene.world.move_to(&mut scene.network, id, line, 257.0, false));
    let found = events(&mut scene, id, 10.0, 6.0);
    assert_events(&found, &[(0, 295.0), (1, 295.0)]);
}

#[test]
fn a_replica_sets_off_the_events_but_its_protection_stays_as_it_is_told() {
    let only_read = TrackPoint {
        event_if_read: true,
        ..point(60.0)
    };
    let (mut scene, id) = with_points(vec![only_read], 1);
    let protection = |scene: &Scene| scene.state(id).security.protection.clone();
    let before = protection(&scene);
    scene.world.set_replica(id, true);
    let mut place = scene
        .world
        .train_place(id, &scene.network)
        .expect("on the tracks");
    let mut found = Vec::new();
    for _ in 0..600 {
        place.travelled += 0.1;
        place.along += 0.1;
        let shown = ShownPlace {
            anchor: place,
            travelled: place.travelled,
            speed: 5.0,
            acceleration: 0.0,
        };
        assert!(scene.world.show_train(id, &shown, &mut scene.network));
        for effect in scene.frame().effects {
            if let Effect::Event { event, .. } = effect {
                found.push((event, scene.place(id).z));
            }
        }
    }
    assert_events(&found, &[(0, 55.0), (1, 55.0)]);
    assert_eq!(protection(&scene), before);
}

#[test]
fn a_state_put_back_reads_the_same_points() {
    let (mut scene, id) = with_points(vec![point(60.0), point(62.3), point(80.0)], 1);
    events(&mut scene, id, 10.0, 3.2);
    let saved = scene.world.snapshot();
    let tracks = scene.network.save();
    let first = events(&mut scene, id, 10.0, 4.0);
    assert_eq!(first.len(), 6);
    let after = scene.world.snapshot();
    scene.network.restore(&tracks);
    scene
        .world
        .restore(&saved, &scene.network, &mut |_| None)
        .expect("its own state");
    assert_eq!(events(&mut scene, id, 10.0, 4.0), first);
    assert_same(&scene.world.snapshot(), &after);
}

/// A scenery with one memory cell, that of the radio block centre 1.
struct Centre(&'static str);

impl Signs for Centre {
    fn sign(&self, _event: EventId) -> Option<Told<'_>> {
        None
    }

    fn cell_named(&self, name: &str) -> Option<Told<'_>> {
        (name == "etcs_rbc_1").then(|| Told {
            command: self.0.into(),
            values: [0.0; 2],
            position: DVec3::ZERO,
            from_cell: true,
        })
    }
}

#[test]
fn the_radio_block_centre_sends_its_messages_every_two_seconds() {
    let (mut scene, _) = with_points(vec![point(60.0)], 1);
    let id = scene.put_with("engine", "line", 130.0, |placing| {
        placing.stock = stock_with(|fiz| {
            fiz.control.security.etcs_level2 = true;
            fiz.control.security.magnet_location = 2.0;
        });
    });
    occupy(&mut scene, id, 1);
    let body = scene.world.fleet.vehicle_mut(id).expect("there");
    body.state
        .security
        .protection
        .atp
        .etcs_start_directly(EtcsLevel::Level2, etcs_train());
    let etcs = |scene: &Scene| -> EtcsOnboard {
        let atp = &scene.state(id).security.protection.atp;
        atp.etcs().expect("it has one").clone()
    };
    let turn = |scene: &mut Scene, time: f64, signs: &dyn Signs| {
        scene.world.time = time;
        let around = Surroundings {
            points: Some(&scene.points),
            signs,
            ..Surroundings::of(&mut scene.network, &mut scene.wires)
        };
        scene.world.read_points(id, &around);
    };
    assert!(etcs(&scene).radio_session());
    let before = etcs(&scene);
    // a centre out of order says nothing, and is asked again only after 2 s
    turn(&mut scene, 10.0, &Centre("off"));
    turn(&mut scene, 11.9, &Centre("stop"));
    assert_eq!(etcs(&scene), before);
    turn(&mut scene, 12.1, &Centre("Stop"));
    assert_eq!(etcs(&scene).mode(), EtcsMode::Trip);

    // one in order gives the authority of the route: the line has no signal, and its end is 277 m from the middle
    scene
        .world
        .fleet
        .vehicle_mut(id)
        .expect("there")
        .state
        .security
        .protection
        .atp
        .etcs_start_directly(EtcsLevel::Level2, etcs_train());
    let started = etcs(&scene);
    turn(&mut scene, 13.0, &NoSigns);
    assert_eq!(etcs(&scene), started);
    turn(&mut scene, 14.2, &NoSigns);
    assert_ne!(etcs(&scene), started);
}

fn etcs_train() -> TrainData {
    TrainData {
        length: 14.0,
        brake_percentage: 100.0,
        max_speed: 100.0,
        ..TrainData::default()
    }
}
