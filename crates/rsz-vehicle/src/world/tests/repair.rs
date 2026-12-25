// SPDX-License-Identifier: MPL-2.0
//! A train put right and moved by the hand of an instructor.

use rsz_physics::types::Damage;

use crate::world::testing::Scene;

#[test]
fn a_repaired_train_stands() {
    let mut scene = Scene::line(1000.0);
    let train = scene.train("a", "line", 300.0, 3);
    scene.push(&train, 12.0);
    scene.run(0.5);
    assert!(scene.state(train[1]).body.velocity.abs() > 5.0);
    let body = scene.world.fleet_mut().vehicle_mut(train[2]).expect("there");
    body.state.body.damage.insert(Damage::WHEEL_WEAR);
    assert!(scene.world.repair_train(train[1]));
    scene.run(0.5);
    for id in &train {
        let body = &scene.state(*id).body;
        assert!(body.velocity.abs() < 0.05, "{}", body.velocity);
        assert!(body.damage.is_none());
    }
}

#[test]
fn a_train_is_moved_as_a_whole_and_never_off_the_end_of_the_track() {
    let mut scene = Scene::line(1000.0);
    let train = scene.train("a", "line", 300.0, 3);
    scene.frame();
    let places = |scene: &Scene| train.iter().map(|id| scene.place(*id).z).collect::<Vec<_>>();
    let before = places(&scene);
    // by any of its vehicles
    assert!(scene.world.shift_train(&mut scene.network, train[2], 500.0));
    scene.frame();
    for (before, now) in before.iter().zip(places(&scene)) {
        assert!((now - before - 500.0).abs() < 0.01, "from {before} to {now}");
    }
    assert!(!scene.world.shift_train(&mut scene.network, train[0], 500.0));
    assert!(!scene.world.shift_train(&mut scene.network, train[0], f64::NAN));
    assert!(scene.world.shift_train(&mut scene.network, train[0], -500.0));
    scene.frame();
    for (before, now) in before.iter().zip(places(&scene)) {
        assert!((now - before).abs() < 0.01, "from {before} to {now}");
    }
}
