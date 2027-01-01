// SPDX-License-Identifier: MPL-2.0
//! The state of the tracks: uneven ones, cants, buckles, snow, damage and friction.

use rsz_scenery::WeldedRail;

use super::*;
use crate::rail_joints::JointOf;

/// A line of uneven tracks with a switch in it, laid both ways.
fn uneven_line(value: &str) -> Layout {
    let mut layout = junction();
    for entry in &mut layout.entries {
        if let Item::Track(track) = &mut entry.item {
            track.joint_distance = 25.0;
            track.uneven = Some(Uneven::from_attribute(value, track.kind == TrackKind::Switch));
        }
    }
    layout
}

#[test]
fn an_uneven_line_is_gone_along_smoothly() {
    let mut network = uneven_line("12").build();
    let even = junction().build();
    let mut car = Car::new();
    car.put(&mut network, "before", true, 1.0);
    let (mut last, mut most) = (*car.axle.placement(), 0.0_f64);
    for step in 0..4400 {
        car.go(&mut network, 0.05);
        let place = *car.axle.placement();
        assert!((place.position.y - last.position.y).abs() < 1e-3, "step {step}");
        assert!((place.position.x - last.position.x).abs() < 1e-3, "step {step}");
        assert!((place.roll - last.roll).abs() < 1e-3, "step {step}");
        let design = even.placement(car.axle.track().unwrap(), car.axle.path(), car.axle.distance());
        assert_eq!((place.slope, place.heading), (design.slope, design.heading));
        most = most.max((place.position - design.position).length());
        last = place;
    }
    assert!(most > 0.002 && most < 0.1, "{most}");
    // the joints of the rails run on from track to track, whichever way they are laid
    let ahead = network.find("ahead").unwrap();
    let phase = |distance| network.rail_phase(ahead, distance).unwrap();
    assert!(((phase(10.0) - phase(4.0)).rem_euclid(25.0) - 6.0).abs() < 1e-9);
    assert_eq!(even.rail_phase(ahead, 10.0), None);
    assert!(network.uneven_bend(ahead, 0, 30.0).length() > 0.0);
    assert_eq!(even.uneven_bend(ahead, 0, 30.0), DVec3::ZERO);
}

#[test]
fn the_joints_run_on_over_tracks_laid_both_ways() {
    let mut layout = Layout::default();
    for (name, from, to) in [("a", 0.0, 40.0), ("b", 90.0, 40.0), ("c", 90.0, 170.0)] {
        let track = layout.plain(name, at(0.0, from), at(0.0, to));
        track.joint_distance = 25.0;
        track.uneven = Some(Uneven::from_attribute("10", false));
    }
    let network = layout.build();
    let phase = |name: &str, distance| network.rail_phase(network.find(name).unwrap(), distance).unwrap();
    for (name, distance, z) in [
        ("a", 30.0, 30.0),
        ("b", 0.0, 90.0),
        ("b", 45.0, 45.0),
        ("c", 20.0, 110.0),
    ] {
        let expected = z % 25.0;
        assert!(
            (phase(name, distance) - expected).abs() < 0.01,
            "{name} {distance}"
        );
    }
}

/// PR 199: even tracks have joints too, which run on like those which dip, and a switch has some at its ends and behind its blades.
#[test]
fn joints_of_even_tracks_run_on_and_switches_have_their_own() {
    let mut layout = Layout::default();
    for (name, from, to) in [("a", 0.0, 40.0), ("b", 90.0, 40.0), ("welded", 90.0, 170.0)] {
        layout.plain(name, at(0.0, from), at(0.0, to)).joint_distance = 25.0;
    }
    let Item::Track(track) = &mut layout.entries[2].item else {
        unreachable!()
    };
    track.welded = Some(WeldedRail::default());
    layout
        .plain("before", at(50.0, -60.0), at(50.0, 0.0))
        .joint_distance = 25.0;
    layout.switch("points", at(50.0, 0.0)).joint_distance = 12.0;
    layout
        .plain("after", at(50.0, 30.0), at(50.0, 90.0))
        .joint_distance = 999.0;
    let network = layout.build();
    let id = |network: &Network, name: &str| network.find(name).unwrap();
    for (name, distance, z) in [("a", 30.0, 30.0), ("b", 0.0, 90.0), ("b", 45.0, 45.0)] {
        let phase = network.joint_phase(id(&network, name), distance).unwrap();
        assert!((phase - z % 25.0).abs() < 1e-6, "{name} {distance} {phase}");
        // nothing dips, so the wheels are told nothing by the older one
        assert_eq!(network.rail_phase(id(&network, name), distance), None);
    }
    for name in ["welded", "after"] {
        assert_eq!(network.joint_phase(id(&network, name), 20.0), None, "{name}");
    }
    // the blades and the frogs have joints unless they are turned off
    assert!(network.joint_of_switch(id(&network, "before"), 0, 59.0).is_some());
    let (plain, _) = layout.build_with(Settings {
        switch_joints: false,
        ..Settings::default()
    });
    assert_eq!(plain.joint_phase(id(&plain, "points"), 20.0), None);
    assert_eq!(plain.joint_of_switch(id(&plain, "before"), 0, 59.0), None);
    // louder in the cold, and as before where there is none
    let clatter = |name: &str, heat: f64| network.joint_clatter(id(&network, name), heat);
    assert_eq!((clatter("a", 45.0), clatter("welded", -20.0)), (0.5, 1.0));
    assert!((clatter("a", -20.0) - 0.5 - 0.5 * 18.6875 / 7.0).abs() < 1e-9);

    let (mut network, _) = layout.build_with(Settings {
        switch_joints: true,
        ..Settings::default()
    });
    let points = id(&network, "points");
    let phase = |network: &Network, distance| network.joint_phase(points, distance);
    // 65 % of 30 m for a blade nobody knows better
    assert_eq!(
        (phase(&network, 10.0), phase(&network, 20.5)),
        (Some(0.0), Some(1.0))
    );
    network.set_blade_lengths([(points, [8.0, 9.0])]);
    assert_eq!(
        (phase(&network, 7.0), phase(&network, 21.0)),
        (Some(0.0), Some(1.0))
    );
    let see = |track: &str, path, distance| {
        let joint = network
            .joint_of_switch(id(&network, track), path, distance)
            .unwrap();
        assert_eq!((joint.switch, joint.solid), (points, false));
        (joint.of, (joint.at * 1e6).round() / 1e6)
    };
    assert_eq!(see("before", 0, 59.5), (JointOf::Start, -0.5));
    assert_eq!(see("points", 0, 0.5), (JointOf::Start, 0.5));
    assert_eq!(see("points", 1, 9.5), (JointOf::Heel(1), 0.5));
    assert_eq!(see("points", 0, 29.0), (JointOf::End(0), 1.0));
    assert_eq!(see("after", 0, 2.0), (JointOf::End(0), -2.0));
    // with gfx.railjoints off there are none
    let (off, _) = layout.build_with(Settings {
        rail_joints: false,
        switch_joints: true,
        ..Settings::default()
    });
    assert!(off.joint_phase(id(&off, "a"), 30.0).is_none() && off.joint_phase(points, 20.0).is_none());
}

#[test]
fn a_switch_takes_the_unevenness_of_what_is_joined_to_it() {
    let mut layout = uneven_line("12");
    // the switch is even: nothing in it, and a plain track comes to that
    let Item::Track(track) = &mut layout.entries[1].item else {
        unreachable!()
    };
    track.uneven = None;
    let network = layout.build();
    let points = network.find("points").unwrap();
    let ahead = network.find("ahead").unwrap();
    assert!(!network.uneven_at(points, 0, 15.0).any());
    assert_eq!(network.uneven_at(ahead, 0, 0.0).up, 0.0);
    assert!(network.uneven_at(ahead, 0, 50.0).up > 0.0);
}

#[test]
fn the_cant_is_shared_where_tracks_meet() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0)).paths[0]
        .whole
        .roll = [0.0, 2.0];
    // laid the other way: its cant leans to the other side
    layout.plain("b", at(0.0, 200.0), at(0.0, 100.0)).paths[0]
        .whole
        .roll = [0.0, -4.0];
    let mut network = layout.build();
    let rolls = |network: &Network, name: &str| {
        network
            .track(network.find(name).unwrap())
            .unwrap()
            .path(0)
            .rolls()[1]
            .to_degrees()
    };
    // the ends are raised by their own cant, 2.6 cm apart: they aren't joined
    assert_eq!(link(&network, "a", 0, 1), None);
    layout.entries.clear();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0)).paths[0]
        .whole
        .roll = [0.0, 2.0];
    layout.plain("b", at(0.0, 200.0), at(0.0, 100.0)).paths[0]
        .whole
        .roll = [0.0, -3.0];
    network = layout.build();
    assert!((rolls(&network, "a") - 2.5).abs() < 1e-4 && (rolls(&network, "b") + 2.5).abs() < 1e-4);
}

fn hot(buckling: Buckling, worked: bool) -> Network {
    let mut layout = Layout::default();
    for index in 0..3 {
        let from = f64::from(index) * 150.0;
        let track = layout.plain(
            ["a", "b", "c"][index as usize],
            at(0.0, from),
            at(0.0, from + 150.0),
        );
        track.welded = Some(rsz_scenery::WeldedRail {
            worked: worked && index == 1,
            ..rsz_scenery::WeldedRail::default()
        });
    }
    let settings = Settings {
        buckling,
        seed: 3,
        ..Settings::default()
    };
    layout.build_with(settings).0
}

#[test]
fn the_heat_buckles_a_track() {
    let mut network = hot(Buckling::Automatic, true);
    let b = network.find("b").unwrap();
    let mut effects = Vec::new();
    network.set_rail_temperature(20.0);
    network.update(0.01, &mut effects);
    assert!(network.weak_spots().contains(&b) && effects.is_empty());
    network.set_rail_temperature(80.0);
    network.update(1.0, &mut effects);
    assert!(effects.is_empty(), "the temperature is looked at once a minute");
    network.update(60.0, &mut effects);
    assert_eq!(effects, [Effect::Moved { track: b }]);
    let buckle = network.state(b).buckle.unwrap();
    assert!((buckle.amplitude.abs() - 0.4).abs() < 1e-6);
    let place = network.placement(b, 0, buckle.centre);
    let design = hot(Buckling::Off, true).placement(b, 0, buckle.centre);
    assert!(((place.position - design.position).length() - 0.4).abs() < 1e-3);
    assert!(network.buckle_curvature(b, buckle.centre, 2.5).abs() > 0.01);
    // straightened by an event
    let straight = Buckle {
        amplitude: 0.0,
        ..buckle::natural(false)
    };
    assert!(network.buckle(b, &straight, &mut effects));
    assert_eq!(network.placement(b, 0, 20.0).position.x, 0.0);
    // without the weak spots by lot
    let mut cold = hot(Buckling::Scenery, true);
    cold.set_rail_temperature(90.0);
    cold.update(120.0, &mut effects);
    assert!(cold.weak_spots().is_empty());
    assert!(!hot(Buckling::Off, true).buckle(b, &buckle::natural(false), &mut effects));
}

#[test]
fn a_track_buckles_under_a_train() {
    let mut network = hot(Buckling::Automatic, true);
    let b = network.find("b").unwrap();
    let mut effects = Vec::new();
    // between the limits of a weak bed: 22 K and 32 K over the neutral temperature
    network.set_rail_temperature(f64::from(network.track(b).unwrap().welded.neutral) + 31.0);
    network.update(0.01, &mut effects);
    assert!(effects.is_empty());
    for pass in 0..40 {
        let mut car = Car::new();
        car.speed = 100.0;
        car.put(&mut network, "a", true, 140.0);
        car.go(&mut network, 100.0);
        car.go(&mut network, 100.0);
        car.with(|axle, run, effects| {
            network.remove_vehicle(axle.track().unwrap(), run.vehicle);
            axle.remove(&mut network, run.vehicle, effects);
        });
        network.update(0.01, &mut effects);
        if network.state(b).buckle.is_some() {
            assert_eq!(effects, [Effect::Moved { track: b }]);
            assert!(pass < 20);
            return;
        }
    }
    panic!("no pass buckled it");
}

#[test]
fn snow_and_wheels_on_a_track() {
    let mut network = junction().build();
    let ahead = network.find("ahead").unwrap();
    let fallen = |brought| Snowfall {
        brought,
        depth: brought,
        drift: 0.0,
    };
    let depth =
        |network: &Network, distance, brought| network.snow_at(ahead, distance, 1.0, &fallen(brought));
    assert_eq!(depth(&network, 10.0, 0.2), 0.2);
    network.clear_snow(ahead, 0, 10.0, &fallen(0.2));
    network.clear_snow(ahead, 0, 30.0, &fallen(0.2));
    assert_eq!(
        (depth(&network, 20.0, 0.25), depth(&network, 50.0, 0.25)),
        (0.25 - 0.2, 0.25)
    );
    // the snow takes back what a passage didn't go all along
    network.update(100.0, &mut Vec::new());
    for distance in [100.0, 60.0, 0.5] {
        network.clear_snow(ahead, 0, distance, &fallen(0.25));
    }
    assert_eq!(depth(&network, 20.0, 0.25), 0.0);
    // sunk in the snow around, it gets more of it
    let drifting = Snowfall {
        brought: 1.0,
        depth: 0.1,
        drift: 1.0,
    };
    assert!((network.snow_at(ahead, 20.0, 1.0, &drifting) - 0.25).abs() < 1e-12);
    assert_eq!(network.since_wheels(ahead, 20.0), None);
    network.wheels_over(ahead, 0, 20.0);
    network.update(5.0, &mut Vec::new());
    assert_eq!(
        (
            network.since_wheels(ahead, 20.5),
            network.since_wheels(ahead, 40.0)
        ),
        (Some(5.0), None)
    );
}

#[test]
fn who_draws_the_tracks_learns_what_was_cleared() {
    let mut network = junction().build();
    let ahead = network.find("ahead").unwrap();
    let snow = Snowfall {
        brought: 0.2,
        depth: 0.4,
        drift: 0.0,
    };
    assert!(network.swept().is_empty());
    let before = network.sweeps();
    network.clear_snow(ahead, 0, 10.0, &snow);
    network.clear_snow(ahead, 0, 30.0, &snow);
    assert_ne!(network.sweeps(), before);
    let swept = network.swept();
    assert_eq!(swept.len(), 1);
    assert_eq!(swept[&ahead].stretch, Some([10.0, 30.0, 0.2]));
    let later = Snowfall {
        brought: 0.25,
        ..snow
    };
    for distance in [0.0, 9.5, 20.0, 31.5, 60.0] {
        assert_eq!(
            swept[&ahead].depth(distance, 1.0, &later),
            network.snow_at(ahead, distance, 1.0, &later)
        );
    }
    // who joins, or goes on from a saved drive, has the same
    let mut other = junction().build();
    let changed = other.sweeps();
    other.restore(&network.save());
    assert_eq!(other.swept(), swept);
    assert_ne!(other.sweeps(), changed);
}

#[test]
fn a_derailer_and_a_road() {
    let mut layout = Layout::default();
    layout.plain("derailer", at(0.0, 0.0), at(0.0, 10.0)).damage = 5;
    layout.plain("road", at(9.0, 0.0), at(9.0, 10.0)).way = Way::Road;
    let mut network = layout.build();
    let throw = |network: &mut Network, name: &str, state| {
        let track = network.find(name).unwrap();
        let thrown = network.throw(track, state, -1.0, -1.0, &mut Vec::new());
        (thrown, network.state(track).damage)
    };
    assert_eq!(throw(&mut network, "derailer", 1), (Thrown::Done, 133));
    assert_eq!(throw(&mut network, "derailer", 0), (Thrown::Done, 5));
    assert_eq!(throw(&mut network, "road", 1), (Thrown::NotASwitch, 0));
    assert_eq!(
        network.throw(TrackId(99), 1, 0.0, 0.0, &mut Vec::new()),
        Thrown::NotASwitch
    );
}

#[test]
fn what_a_track_refers_to_and_there_is_not() {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, 0.0), at(0.0, 10.0));
    track.events.any[0] = vec!["ghost".into()];
    track.friction_cell = Some("cell".into());
    layout.plain("b", at(5.0, 0.0), at(5.0, 0.0));
    layout.plain("c", at(5.0, f64::NAN), at(5.0, 0.0));
    let (network, told) = layout.build_with(Settings::default());
    assert_eq!(told.len(), 4, "{told:?}");
    assert_eq!(network.friction(TrackId(0), |_| Some([2.0, 0.0])), 0.15);
    layout.known = vec!["ghost", "cell"];
    let network = layout.build_with(Settings::default()).0;
    assert_eq!(network.friction(TrackId(0), |_| Some([2.0, 0.01])), 0.31);
    assert_eq!(network.friction(TrackId(0), |_| None), 0.15);
}
