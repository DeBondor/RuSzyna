// SPDX-License-Identifier: MPL-2.0
//! Vehicles running forked: a switch thrown under them.

use rsz_core::TrackId;
use rsz_physics::settings::DerailmentModel;
use rsz_physics::types::Damage;

use super::*;

/// A line with a switch 200 m from its start, whose branch goes off to the left.
fn scene(derailment: DerailmentModel) -> (Scene, TrackId) {
    let mut layout = Layout::default();
    layout.plain("before", at(0.0, -200.0), at(0.0, 0.0));
    layout.switch("switch", at(0.0, 0.0));
    layout.plain("straight", at(0.0, 30.0), at(0.0, 300.0));
    layout.plain("aside", at(3.0, 30.0), at(30.0, 300.0));
    let physics = rsz_physics::Settings {
        derailment,
        ..Default::default()
    };
    let scene = Scene::with(&layout, physics, Settings::default());
    let switch = scene.network.find("switch").expect("there");
    (scene, switch)
}

/// Steps till an axle of a vehicle, 0 for the front one, is on the switch, and throws it to the branch.
fn throw_behind(scene: &mut Scene, id: VehicleId, axle: usize, switch: TrackId) {
    for _ in 0..500 {
        scene.frame();
        let axles = scene.world.vehicle(id).expect("there").axles();
        if axles[axle].track() == Some(switch) {
            let thrown = scene.network.throw(switch, 1, -1.0, -1.0, &mut Vec::new());
            assert_eq!(thrown, rsz_track::Thrown::Done);
            return;
        }
    }
    panic!("it never came there");
}

fn is_derailed(scene: &Scene, id: VehicleId) -> bool {
    scene.state(id).body.damage.has(Damage::DERAILED)
}

#[test]
fn a_switch_thrown_between_the_bogies_derails_the_vehicle_as_they_part() {
    let (mut scene, switch) = scene(DerailmentModel::Physical);
    let id = scene.put("wagon", "before", 180.0);
    scene.push(&[id], 5.0);
    throw_behind(&mut scene, id, 0, switch);
    // the rear axle comes to the points and goes its own way: at first the bogies turn far enough
    let mut forked = 0;
    let mut notices = Vec::new();
    for _ in 0..1000 {
        notices.extend(scene.frame().notices);
        let vehicle = scene.world.vehicle(id).expect("there");
        if is_derailed(&scene, id) {
            break;
        }
        if !vehicle.state.forks.is_empty() {
            assert!(vehicle.state.forks.are_bogies_apart(vehicle.axles()));
            forked += 1;
        }
    }
    assert!(is_derailed(&scene, id));
    assert!(forked > 5, "{forked}");
    let [Notice::Derailed { vehicle, notice }] = &notices[..] else {
        panic!("{notices:?}")
    };
    assert_eq!((*vehicle, &*notice.vehicle), (id, "wagon"));
    assert_eq!(notice.reason, rsz_dynamics::derailment::Reason::Other);
}

#[test]
fn a_switch_thrown_between_two_vehicles_derails_one_of_them_as_their_ends_part() {
    let (mut scene, switch) = scene(DerailmentModel::Physical);
    let train = scene.train("wagon", "before", 190.0, 2);
    let first = train
        .iter()
        .copied()
        .max_by(|one, other| scene.place(*one).z.total_cmp(&scene.place(*other).z))
        .expect("two of them");
    let last = train
        .iter()
        .copied()
        .find(|id| *id != first)
        .expect("two of them");
    scene.push(&train, 5.0);
    throw_behind(&mut scene, first, 1, switch);
    let report = scene.run(8.0);
    assert!(is_derailed(&scene, last), "{:?}", report.notices);
    let reasons: Vec<_> = report
        .notices
        .iter()
        .filter_map(|notice| match notice {
            Notice::Derailed { notice, .. } => Some(notice.reason),
            _ => None,
        })
        .collect();
    assert_eq!(reasons.first(), Some(&rsz_dynamics::derailment::Reason::Other));
}

#[test]
fn with_the_old_models_a_vehicle_goes_on_two_tracks() {
    for model in [DerailmentModel::Old, DerailmentModel::Monitor] {
        let (mut scene, switch) = scene(model);
        let id = scene.put("wagon", "before", 180.0);
        scene.push(&[id], 5.0);
        throw_behind(&mut scene, id, 0, switch);
        scene.run(5.0);
        assert!(!is_derailed(&scene, id), "{model:?}");
        let vehicle = scene.world.vehicle(id).expect("there");
        assert!(vehicle.state.forks.are_bogies_apart(vehicle.axles()), "{model:?}");
    }
}

#[test]
fn a_switch_thrown_behind_a_train_does_nothing_to_it() {
    let (mut scene, switch) = scene(DerailmentModel::Physical);
    let id = scene.put("wagon", "before", 180.0);
    scene.push(&[id], 5.0);
    throw_behind(&mut scene, id, 1, switch);
    let report = scene.run(8.0);
    assert!(!is_derailed(&scene, id) && report.notices.is_empty());
    assert!(scene.world.vehicle(id).expect("there").state.forks.is_empty());
    assert!(scene.place(id).x.abs() < 0.01);
}
