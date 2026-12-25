// SPDX-License-Identifier: MPL-2.0
use std::sync::Arc;

use rsz_scenery::Uneven;
use rsz_vehicle_def::fiz::EngineKind;

use super::super::network::ShownPlace;
use super::*;
use crate::shake::{Motion, Shake, Strength};

fn with_clatter(stock: &Stock) -> Arc<Stock> {
    let mut own = stock.clone();
    own.mmd.sounds.wheel_clatter = [6.0, -6.0]
        .map(|along| rsz_vehicle_def::mmd::WheelClatter {
            along,
            ..Default::default()
        })
        .into();
    own.into()
}

#[test]
fn shake_at_rest_stays_zero_and_never_disturbs_other_dice() {
    let mut scene = Scene::line(500.0);
    let id = scene.put("wagon", "line", 100.0);
    let dice_before = scene.world.vehicle(id).expect("there").state.dice.clone();
    for frame in 0..50 {
        scene.frame();
        scene
            .world
            .shake(id, Strength::default(), true, &scene.network, frame, 0.02);
    }
    let state = &scene.world.vehicle(id).expect("there").state;
    assert_eq!(state.shake.now, Motion::default());
    assert_eq!(state.dice, dice_before);
}

#[test]
fn shake_at_speed_is_deterministic_and_responds_to_joints_unevenness_and_diesel_idle() {
    let make_scene = |uneven: bool, damage: i32| {
        let mut layout = Layout::default();
        let track = layout.plain("line", at(0.0, 0.0), at(0.0, 2000.0));
        track.joint_distance = 25.0;
        track.damage = damage;
        if uneven {
            track.uneven = Some(Uneven {
                value: 18.0,
                ..Uneven::default()
            });
        }
        let mut scene = Scene::new(&layout);
        let kind = with_clatter(&stock());
        let id = scene.put_with("wagon", "line", 100.0, |placing| placing.stock = kind);
        scene.push(&[id], 80.0 / 3.6);
        (scene, id)
    };

    // two independent worlds with the same seed produce bit-identical shake
    let run_shake = |uneven: bool, damage: i32| {
        let (mut scene, id) = make_scene(uneven, damage);
        let mut peak = 0.0_f64;
        for frame in 0..150 {
            scene.frame();
            scene
                .world
                .shake(id, Strength::default(), true, &scene.network, frame, 0.02);
            peak = peak.max(
                scene
                    .world
                    .vehicle(id)
                    .expect("there")
                    .state
                    .shake
                    .now
                    .offset
                    .length(),
            );
        }
        (scene.world.vehicle(id).expect("there").state.shake.clone(), peak)
    };

    let (smooth_a, smooth_peak) = run_shake(false, 0);
    let (smooth_b, _) = run_shake(false, 0);
    assert_eq!(smooth_a, smooth_b, "identical worlds agree to the bit");
    assert!(
        smooth_peak > 1e-4,
        "smooth track at 80 km/h shakes: {smooth_peak}"
    );

    let (_, uneven_peak) = run_shake(true, 0);
    assert!(
        uneven_peak > 1e-4,
        "uneven track with joint dips shakes: {uneven_peak}"
    );

    let (_, damaged_peak) = run_shake(false, 128);
    assert!(
        damaged_peak > 1e-4,
        "damaged track joints jolt the vehicle: {damaged_peak}"
    );

    // diesel engine at idle shakes even while standing
    let mut scene = Scene::line(500.0);
    let diesel = stock_with(|fiz| fiz.engine.kind = EngineKind::DieselEngine);
    let id = scene.put_with("diesel", "line", 100.0, |placing| placing.stock = diesel);
    scene.world.fleet_mut().with_own_turn(id, |turn| {
        turn.state_mut().traction.revolutions = 7.0;
    });
    let mut peak_x = 0.0_f64;
    for frame in 0..100 {
        scene.frame();
        scene.world.fleet_mut().with_own_turn(id, |turn| {
            let t = &mut turn.state_mut().traction;
            t.revolutions = 7.0;
            t.crank_angle += 7.0 * 0.02;
        });
        scene
            .world
            .shake(id, Strength::default(), true, &scene.network, frame, 0.02);
        peak_x = peak_x.max(
            scene
                .world
                .vehicle(id)
                .expect("there")
                .state
                .shake
                .now
                .offset
                .x
                .abs(),
        );
    }
    assert!(peak_x > 1e-4, "diesel idle shakes sideways: {peak_x}");

    scene.world.reset_shake(id);
    assert_eq!(
        scene.world.vehicle(id).expect("there").state.shake,
        Shake::default()
    );
}

#[test]
fn a_replica_feels_the_same_shake_over_uneven_joints() {
    let mut layout = Layout::default();
    let track = layout.plain("line", at(0.0, 0.0), at(0.0, 2000.0));
    track.joint_distance = 25.0;
    track.uneven = Some(Uneven {
        value: 18.0,
        ..Uneven::default()
    });
    let mut host = Scene::new(&layout);
    let mut guest = Scene::new(&layout);
    let kind = with_clatter(&stock());
    let id = host.put_with("wagon", "line", 100.0, |placing| {
        placing.stock = Arc::clone(&kind)
    });
    assert_eq!(
        guest.put_with("wagon", "line", 100.0, |placing| placing.stock = kind),
        id
    );
    guest.world.set_replica(id, true);
    host.push(&[id], 80.0 / 3.6);

    let mut max_diff = 0.0_f64;
    let mut host_peak = 0.0_f64;
    for frame in 0..120 {
        host.frame();
        host.world
            .shake(id, Strength::default(), true, &host.network, frame, 0.02);
        let anchor = host.world.train_place(id, &host.network).expect("on the tracks");
        let shown = ShownPlace {
            anchor,
            travelled: anchor.travelled,
            speed: anchor.speed,
            acceleration: anchor.acceleration,
        };
        assert!(guest.world.show_train(id, &shown, &mut guest.network));
        guest.frame();
        guest
            .world
            .shake(id, Strength::default(), true, &guest.network, frame, 0.02);

        let a = host.world.vehicle(id).expect("host").state.shake.now.offset;
        let b = guest.world.vehicle(id).expect("guest").state.shake.now.offset;
        host_peak = host_peak.max(a.length());
        max_diff = max_diff.max(a.distance(b));
    }
    assert!(host_peak > 1e-4, "host shook: {host_peak}");
    assert!(
        max_diff < 5e-4,
        "host and guest felt different shake: max_diff={max_diff} (host_peak={host_peak})"
    );
}
