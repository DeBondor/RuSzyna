// SPDX-License-Identifier: MPL-2.0
use rsz_physics::FrameTime;
use rsz_physics::types::Damage;
use rsz_scenery::TrackKind;
use rsz_track::Effect;
use rsz_vehicle_def::fiz::Couplings;

use super::*;
use crate::num::near_eps;

#[test]
fn a_moving_vehicle_goes_along_the_track() {
    let mut scene = Scene::line(500.0);
    let id = scene.put("wagon", "line", 100.0);
    scene.push(&[id], 10.0);
    let from = scene.place(id);
    scene.run(5.0);
    let gone = scene.place(id).z - from.z;
    // the resistance takes a little off
    assert!((48.0..50.0).contains(&gone), "{gone}");
    assert!(near_eps(
        scene.world.vehicle(id).expect("there").state.travelled,
        gone,
        1e-6
    ));
    assert!(near_eps(scene.state(id).body.distance * 1000.0, gone, 0.01));
    assert!(near_eps(scene.world.time(), 5.0, 1e-9));
}

#[test]
fn a_frame_of_no_length_changes_nothing() {
    let mut scene = Scene::line(500.0);
    let id = scene.put("wagon", "line", 100.0);
    scene.push(&[id], 10.0);
    // so that nothing is left to tell
    scene.run(0.1);
    let before = scene.world.snapshot();
    scene.steps = 0;
    scene.frame();
    assert_same(&scene.world.snapshot(), &before);
}

#[test]
fn a_vehicle_at_rest_stays_where_it_is() {
    let mut scene = Scene::line(500.0);
    scene.world.fleet_mut().settings_mut().rest_when_held = true;
    let train = scene.train("wagon", "line", 200.0, 3);
    let from: Vec<_> = train.iter().map(|id| scene.place(*id)).collect();
    let report = scene.run(20.0);
    for (id, from) in train.iter().zip(from) {
        assert!(scene.place(*id).distance(from) < 0.02);
        let body = &scene.state(*id).body;
        assert!(!body.awake, "{} {}", body.velocity, body.acceleration);
    }
    assert_eq!(report.notices, []);
}

#[test]
fn a_train_finds_its_neighbours_and_runs_into_them() {
    let mut scene = Scene::line(1000.0);
    let standing = scene.train("standing", "line", 300.0, 2);
    let coming = scene.train("coming", "line", 200.0, 2);
    scene.frame();
    let tail = *standing.last().expect("two");
    let neighbour = scene.state(coming[0]).neighbours[End::Front].expect("ahead of it");
    assert_eq!((neighbour.vehicle, neighbour.end), (tail, End::Rear));
    assert!(near_eps(
        f64::from(neighbour.distance),
        100.0 - 2.0 * length(),
        0.02
    ));
    let found = scene
        .world
        .find_ahead(coming[0], End::Front, 200.0, true, &scene.network)
        .expect("the same");
    assert_eq!(found.vehicle, tail);
    assert_eq!(scene.state(coming[1]).neighbours[End::Rear], None);

    scene.push(&coming, 2.0);
    scene.run(60.0);
    let first = scene.place(standing[0]).z;
    assert!(first > 300.0 - 0.5 * length() + 0.5, "it was pushed: {first}");
    let order: Vec<f64> = standing
        .iter()
        .chain(&coming)
        .map(|id| scene.place(*id).z)
        .collect();
    assert!(order.is_sorted_by(|one, next| one > next), "{order:?}");
}

#[test]
fn vehicles_past_the_end_of_the_track_derail_and_come_to_rest_on_the_ground() {
    let mut scene = Scene::line(300.0);
    let id = scene.put("wagon", "line", 280.0);
    scene.push(&[id], 10.0);
    let report = scene.run(30.0);
    assert!(scene.state(id).body.damage.has(Damage::DERAILED));
    let state = scene.state(id);
    assert!(state.off_track.active && state.off_track.is_at_rest());
    let place = scene.place(id).z;
    assert!((290.0..340.0).contains(&place), "{place}");
    let [Notice::Derailed { vehicle, notice }] = &report.notices[..] else {
        panic!("{:?}", report.notices)
    };
    assert_eq!(
        (*vehicle, &*notice.vehicle, &*notice.track),
        (id, "wagon", "line")
    );
    // still at rest later on
    scene.run(5.0);
    assert!((scene.place(id).z - place).abs() < 0.01);
}

fn with_switch() -> Layout {
    let mut layout = Layout::default();
    layout.plain("before", at(0.0, -200.0), at(0.0, 0.0));
    layout.switch("switch", at(0.0, 0.0));
    layout.plain("straight", at(0.0, 30.0), at(0.0, 300.0));
    layout.plain("aside", at(3.0, 30.0), at(3.0, 300.0));
    layout
}

#[test]
fn a_train_takes_the_way_a_switch_is_set_to() {
    let mut scene = Scene::new(&with_switch());
    let id = scene.put("wagon", "before", 190.0);
    let switch = scene.network.find("switch").expect("there");
    let mut effects = Vec::new();
    scene.network.throw(switch, 1, -1.0, -1.0, &mut effects);
    scene.push(&[id], 10.0);
    scene.run(6.0);
    let place = scene.place(id);
    assert!(near_eps(place.x, 3.0, 0.01), "{place}");
    assert_eq!(
        scene.world.vehicle(id).expect("there").track(),
        scene.network.find("aside")
    );
}

#[test]
fn a_switch_set_against_a_train_goes_over_and_is_told_of() {
    let mut scene = Scene::new(&with_switch());
    let id = scene.put("wagon", "aside", 100.0);
    scene.push(&[id], -10.0);
    let report = scene.run(14.0);
    let through = |notice: &&Notice| matches!(notice, Notice::RunThrough { set: 1, .. });
    assert_eq!(
        report.notices.iter().filter(through).count(),
        1,
        "{:?}",
        report.notices
    );
    let forced = |effect: &&Effect| matches!(effect, Effect::RunThrough { .. });
    assert_eq!(report.effects.iter().filter(forced).count(), 1);
    // below 60 km/h it stays on the rails
    assert!(!scene.state(id).body.damage.has(Damage::DERAILED));
    assert!(near_eps(scene.place(id).x, 0.0, 0.01));
}

#[test]
fn a_faster_one_derails_there() {
    let mut scene = Scene::new(&with_switch());
    let id = scene.put("wagon", "aside", 100.0);
    scene.push(&[id], -20.0);
    let report = scene.run(6.0);
    assert!(scene.state(id).body.damage.has(Damage::DERAILED));
    assert!(
        report
            .notices
            .iter()
            .any(|notice| matches!(notice, Notice::Derailed { .. }))
    );
}

/// The state after a while with several trains, on one thread or on many, on those of the program or on some of its own.
fn busy(parallel: bool, threads: Option<usize>) -> WorldSnapshot {
    let mut layout = Layout::default();
    for number in 0..6 {
        let x = 10.0 * f64::from(number);
        layout.plain(&format!("line{number}"), at(x, 0.0), at(x, 800.0));
    }
    let mut scene = Scene::new(&layout);
    scene.world.fleet_mut().set_parallel(parallel);
    assert!(scene.world.set_threads(threads));
    for number in 0..6 {
        let track = format!("line{number}");
        let coming = scene.train(&format!("coming{number}"), &track, 200.0, 4);
        scene.train(&format!("standing{number}"), &track, 500.0, 3);
        scene.push(&coming, 6.0 + f64::from(number));
    }
    scene.run(40.0);
    scene.world.snapshot()
}

#[test]
fn trains_step_side_by_side_as_one_after_another() {
    let alone = busy(false, None);
    for threads in [None, Some(1), Some(3)] {
        assert_same(&busy(true, threads), &alone);
    }
}

#[test]
fn one_frame_of_many_steps_ends_near_many_of_one() {
    let gone = |steps: u32| {
        let mut scene = Scene::line(800.0);
        scene.steps = steps;
        let train = scene.train("wagon", "line", 200.0, 3);
        scene.push(&train, 15.0);
        scene.run(20.0);
        scene.place(train[0]).z
    };
    assert!(near_eps(gone(1), gone(5), 0.05));
}

#[test]
fn the_wheels_turn_and_clatter_over_the_joints() {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 500.0)).joint_distance = 25.0;
    let mut scene = Scene::new(&layout);
    let mut kind = (*stock()).clone();
    kind.mmd.sounds.wheel_clatter = [6.0, -6.0]
        .map(|along| rsz_vehicle_def::mmd::WheelClatter {
            along,
            ..Default::default()
        })
        .into();
    let id = scene.put_with("wagon", "line", 100.0, |placing| placing.stock = kind.into());
    scene.push(&[id], 10.0);
    let report = scene.run(10.0);
    let clatters = report
        .signs
        .iter()
        .filter(|(_, sign)| matches!(sign, Sign::Clatter(_)))
        .count();
    assert!((7..=8).contains(&clatters), "{clatters}");
    assert!(scene.world.vehicle(id).expect("there").state.moves.wheels.driving != 0.0);
}

/// A wagon with one wheelset goes over a switch at 20 m/s: where it clatters \[m\] and how loud, with the rails as warm as that.
fn over_a_switch(beside: f32, celsius: f64) -> Vec<(f64, f32)> {
    let mut layout = Layout::default();
    layout
        .plain("before", at(0.0, -200.0), at(0.0, 0.0))
        .joint_distance = beside;
    layout.switch("points", at(0.0, 0.0)).joint_distance = 8.0;
    layout
        .plain("after", at(0.0, 30.0), at(0.0, 230.0))
        .joint_distance = beside;
    let mut scene = Scene::new(&layout);
    scene.network.set_rail_temperature(celsius);
    let mut kind = (*stock()).clone();
    kind.mmd.sounds.wheel_clatter = vec![Default::default()];
    let id = scene.put_with("wagon", "before", 190.0, |placing| placing.stock = kind.into());
    scene.push(&[id], 20.0);
    let mut heard = Vec::new();
    for _ in 0..200 {
        for (_, sign) in scene.frame().signs {
            if let Sign::Clatter(clatter) = sign {
                heard.push((scene.place(id).z, clatter.volume));
            }
        }
    }
    heard
}

/// PR 199: the joints at the ends of a switch and behind its blades are heard, by what lies beside it or not.
#[test]
fn the_wheels_clatter_at_the_ends_of_a_switch_and_behind_its_blades() {
    for beside in [-1.0, 0.0, 999.0] {
        let heard = over_a_switch(beside, 20.0);
        let places: Vec<f64> = heard.iter().map(|(place, _)| *place).collect();
        // the blades take 65 % of 30 m, and a rail of 8 m follows them
        let expected = [0.0, 19.5, 27.5, 30.0];
        assert_eq!(places.len(), expected.len(), "{beside}: {places:?}");
        for (place, joint) in places.iter().zip(expected) {
            assert!((place - joint).abs() < 0.8, "{beside}: {places:?}");
        }
    }
}

#[test]
fn the_wheels_are_louder_over_the_gaps_of_a_cold_day() {
    let [cold, hot] = [-20.0, 50.0].map(|celsius| f64::from(over_a_switch(0.0, celsius)[1].1));
    let gap = rsz_track::rail_joints::gap(8.0, -20.0);
    let expected = rsz_track::rail_joints::clatter(gap) / rsz_track::rail_joints::CLOSED_CLATTER;
    assert!(
        expected > 1.5 && (cold / hot - expected).abs() < 1e-6,
        "{cold} {hot}"
    );
}

/// The joints of switches are at their ends and behind their blades, and the gaps are heard by how warm the rails are (tests and
/// `vehicle/dynamic/visual.cpp` of the newer original, `gfx.railjoints`).
#[test]
fn the_wheels_clatter_where_the_joints_of_a_switch_are() {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 100.0)).joint_distance = 25.0;
    layout.switch("points", at(0.0, 100.0)).joint_distance = 15.0;
    layout
        .plain("after", at(0.0, 130.0), at(0.0, 400.0))
        .joint_distance = -1.0;
    let heard = |heat: f64| {
        let mut scene = Scene::new(&layout);
        let points = scene.network.find("points").expect("there");
        scene.network.set_blade_lengths([(points, [10.0, 10.0])]);
        scene.network.set_rail_temperature(heat);
        let mut kind = (*stock()).clone();
        kind.mmd.sounds.wheel_clatter = vec![rsz_vehicle_def::mmd::WheelClatter::default()];
        let id = scene.put_with("wagon", "line", 40.0, |placing| placing.stock = kind.into());
        scene.push(&[id], 10.0);
        let mut heard = Vec::new();
        for _ in 0..1500 {
            for (_, sign) in scene.frame().signs {
                if let Sign::Clatter(clatter) = sign {
                    heard.push((scene.place(id).z, clatter.volume));
                }
            }
        }
        heard
    };
    let warm = heard(20.0);
    let places: Vec<f64> = warm.iter().map(|(z, _)| z.round()).collect();
    // one at each end, one behind the blades and one a rail farther on, none along the blades
    assert_eq!(places, [50.0, 75.0, 100.0, 110.0, 125.0, 130.0]);
    let closed = heard(50.0);
    assert!(closed[0].1 < 0.55 * warm[0].1, "{closed:?} {warm:?}");
}

#[test]
fn coupling_and_parting_keep_the_ids() {
    let mut scene = Scene::line(500.0);
    let first = scene.put("first", "line", 200.0);
    let second = scene.put("second", "line", 200.0 - length() - 0.005);
    scene.frame();
    let done = scene.world.couple(first, End::Rear).expect("near enough");
    assert_eq!(done, Couplings::COUPLER);
    assert!(scene.frame().trains_changed);
    assert!(scene.world.are_connected(first, second, Couplings::COUPLER));
    assert_eq!(
        scene.world.couple(first, End::Front),
        Err(CouplingError::NobodyThere)
    );
    scene.world.uncouple(first, End::Rear).expect("they stand");
    assert!(!scene.world.fleet().are_coupled(first, second));
    assert_eq!(scene.world.ids(), [first, second]);
}

#[test]
fn paused_and_unsound_times_do_nothing() {
    let mut scene = Scene::line(500.0);
    let id = scene.put("wagon", "line", 200.0);
    scene.push(&[id], 10.0);
    for dt in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut around = Surroundings::of(&mut scene.network, &mut scene.wires);
        scene.world.step(&mut around, FrameTime { dt, steps: 1 });
    }
    assert_eq!(scene.world.time(), 0.0);
    assert_eq!(TrackKind::Plain, TrackKind::default());
}
