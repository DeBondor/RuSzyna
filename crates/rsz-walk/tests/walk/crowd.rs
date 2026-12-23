// SPDX-License-Identifier: MPL-2.0
//! People and people.

use crate::coach::*;
use crate::scene::*;
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Frame, Rng, VehicleId, WalkerId};
use rsz_walk::crowd::PERSONAL_SPACE;
use rsz_walk::vehicle::{OpeningKind, Side};
use rsz_walk::*;
use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_2;

const FIRST: Frame = Frame::Vehicle(VehicleId(1));

fn gap(s: &Scene, a: WalkerId, b: WalkerId) -> f64 {
    let p = |id| s.people.get(id).unwrap().feet_in_world(&s.world).unwrap();
    p(a).distance(p(b))
}

#[test]
fn two_who_meet_go_round_each_other() {
    let mut s = Scene::new(DVec3::ZERO, 0.0);
    let other = WalkerId(2);
    s.put(ME, Frame::World, DVec3::ZERO, 0.0);
    s.put(other, Frame::World, DVec3::Z * 6.0, std::f64::consts::PI);
    let mut closest = f64::INFINITY;
    for _ in 0..420 {
        s.step(&BTreeMap::from([(ME, W), (other, W)]));
        closest = closest.min(gap(&s, ME, other));
    }
    assert!(closest > 0.75 * PERSONAL_SPACE, "through each other: {closest}");
    assert!(s.me().position.z > 7.0, "{:?}", s.me());
    assert!(s.people.get(other).unwrap().position.z < -1.0);
}

#[test]
fn somebody_standing_in_the_way_holds_nobody_for_good() {
    // the aisle between the seats is 0.74 m wide
    let mut s = Scene::new(DVec3::ZERO, -0.2);
    s.train(DVec3::ZERO, &coach(), 2);
    let floor = f64::from(FLOOR as f32);
    let blockers: Vec<WalkerId> = (10..13).map(WalkerId).collect();
    for (id, z) in blockers.iter().zip([5.0, 9.45, 11.9]) {
        s.put(*id, FIRST, DVec3::new(0.0, floor, z), 0.0);
    }
    s.put(ME, FIRST, DVec3::new(0.0, floor, 3.5), 0.0);
    let start = s.time;
    let mut past = false;
    while !past && s.time < 20.0 {
        let x = s.me().position.x;
        s.face(DVec2::new(-x, 0.5));
        past = s.hold_until(W, DT, |w| w.position.z > 11.4);
    }
    assert!(past, "{:?}", s.me());
    assert!(
        s.time - start > 5.5,
        "but they do hold one up: {}",
        s.time - start
    );
    for id in blockers {
        let w = s.people.get(id).unwrap();
        assert!(w.is_grounded() && w.position.x.abs() < 0.5, "{w:?}");
    }
}

#[test]
fn a_crowd_in_a_doorway_dissolves() {
    let mut s = Scene::new(DVec3::ZERO, -0.2);
    s.platform(DVec3::ZERO, 0.76);
    s.train(DVec3::ZERO, &coach(), 1);
    s.world.set_side_doors(TRAIN, vehicle::Side::Left, 1.0);
    let mut rng = Rng::named(1, "crowd");
    // 15 want in and 15 want out, through one door
    let mut inputs = BTreeMap::new();
    for i in 0..30 {
        let id = WalkerId(i);
        if i % 2 == 0 {
            let p = DVec3::new(rng.range(2.0, 5.0), 0.76, 11.0 + rng.range(-0.3, 0.3));
            s.put(id, Frame::World, p, -FRAC_PI_2);
        } else {
            let p = DVec3::new(rng.range(-1.0, 0.5), FLOOR, 11.0 + rng.range(-0.3, 0.3));
            s.put(id, FIRST, p, FRAC_PI_2);
        }
        inputs.insert(id, W);
    }
    for _ in 0..(30.0 / DT) as usize {
        // to the door first, then through it
        for i in 0..30 {
            let w = s.people.get_mut(WalkerId(i)).unwrap();
            let (p, way) = (w.position, if i % 2 == 0 { -1.0 } else { 1.0 });
            let before = (1.45 - p.x) * way > 0.4 || ((p.z - 11.0).abs() > 0.2 && (1.45 - p.x) * way > 0.0);
            let to = if before {
                DVec2::new(1.45 - p.x, 11.0 - p.z)
            } else {
                DVec2::new(way, 0.0)
            };
            w.yaw = to.x.atan2(to.y);
        }
        s.step(&inputs);
    }
    let stuck: Vec<_> = s
        .people
        .iter()
        .filter(|(id, w)| {
            let x = w.feet_in_world(&s.world).unwrap().x;
            if id.0 % 2 == 0 { x > 1.0 } else { x < 1.7 }
        })
        .map(|(id, w)| (id, w.frame, w.position))
        .collect();
    assert!(stuck.is_empty(), "{stuck:?}");
}

#[test]
fn people_nudged_apart_by_nobody_stay() {
    let mut s = Scene::new(DVec3::ZERO, 0.0);
    // all on one spot
    for i in 0..5 {
        s.put(WalkerId(i), Frame::World, DVec3::ZERO, 0.0);
    }
    for _ in 0..600 {
        s.step(&BTreeMap::new());
    }
    for i in 0..5 {
        for j in 0..i {
            let d = gap(&s, WalkerId(i), WalkerId(j));
            assert!(d > 0.9 * PERSONAL_SPACE, "{d}");
        }
    }
}

/// 200 people in six coaches and on a platform. The number is in the output with `--nocapture`.
/// What the doors of the vehicle and those between rooms want to know of the people.
#[test]
fn doors_know_who_is_in_them() {
    let mut s = Scene::new(DVec3::ZERO, -0.2);
    s.train(DVec3::new(500.0, 0.0, 900.0), &coach(), 1);
    let (id, body) = (VehicleId(1), Body::default());
    let openings = &coach().openings;
    let find = |k: OpeningKind| openings.iter().position(|o| o.kind == k).unwrap();
    let (door, inner) = (find(OpeningKind::Side(Side::Left)), find(OpeningKind::Interior));
    let (d, i) = (&openings[door], &openings[inner]);
    let ahead = |by: f64| i.center + DVec3::new(i.outward.x, 0.0, i.outward.y) * by;

    s.put(ME, FIRST, d.center, 0.0);
    assert!(s.people.crowd(&s.world).in_doorway(&s.world, id, door, &body));
    s.put(ME, FIRST, d.center - DVec3::X, 0.0);
    assert!(!s.people.crowd(&s.world).in_doorway(&s.world, id, door, &body));
    assert!(!s.people.crowd(&s.world).in_doorway(&s.world, id, 999, &body));

    // the leaf goes away from whoever comes, from either side
    for (by, open, way) in [
        (0.5, 1.0, -1.0),
        (-0.5, 1.0, 1.0),
        (-1.0, 0.5, 1.0),
        (3.0, 0.0, 1.0),
    ] {
        s.put(ME, FIRST, ahead(by), 0.0);
        let (o, w) = s.people.crowd(&s.world).interior_door(&s.world, id, inner);
        assert!((o - open).abs() < 1e-6 && w == way, "{by}: {o} {w}");
    }
    s.put(ME, FIRST, ahead(0.5), 0.0);
    let here = s.me().feet_in_world(&s.world).unwrap();
    assert_eq!(s.people.crowd(&s.world).around(here, 0.1), [ME]);
    assert!(
        s.people
            .crowd(&s.world)
            .around(here + DVec3::X * 2.0, 1.0)
            .is_empty()
    );
}

#[test]
fn the_time_of_a_step_with_200_people() {
    let mut s = Scene::new(DVec3::ZERO, -0.2);
    s.platform(DVec3::ZERO, 0.76);
    s.train(DVec3::ZERO, &coach(), 6);
    let mut rng = Rng::named(5, "many");
    let mut inputs = BTreeMap::new();
    for i in 0..200 {
        let id = WalkerId(i);
        if i % 4 == 0 {
            let p = DVec3::new(rng.range(2.0, 5.5), 0.76, rng.range(-90.0, 90.0));
            s.put(id, Frame::World, p, rng.range(-3.0, 3.0));
        } else {
            let p = coach().place_for(i as usize * 31).unwrap();
            s.put(id, Frame::Vehicle(VehicleId(1 + i % 6)), p, rng.range(-3.0, 3.0));
        }
    }
    let mut worst = 0.0_f64;
    let mut all = 0.0;
    let steps = 600;
    for i in 0..steps {
        if i % 60 == 0 {
            for k in 0..200 {
                let input = WalkInput {
                    turn: rng.range(-0.02, 0.02) as f32,
                    ..W
                };
                inputs.insert(WalkerId(k), input);
            }
        }
        let start = std::time::Instant::now();
        s.step(&inputs);
        let took = start.elapsed().as_secs_f64() * 1e3;
        worst = worst.max(took);
        all += took;
    }
    let mean = all / f64::from(steps);
    println!("200 people: {mean:.2} ms a step in the middle, {worst:.2} ms at worst");
    // far above what it takes, for a machine which is busy with other things
    assert!(mean < 30.0, "{mean} ms");
}
