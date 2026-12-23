// SPDX-License-Identifier: MPL-2.0
//! On the ground: slopes, steps, walls, jumps and falls.

use crate::coach::{block, level, quad, wall};
use crate::scene::*;
use rsz_core::Frame;
use rsz_core::glam::{DVec2, DVec3};
use rsz_walk::*;

const FAR: DVec3 = DVec3::new(-81_234.5, 212.0, 64_321.25);

fn scene() -> Scene {
    let mut s = Scene::new(FAR, 0.0);
    s.put(ME, Frame::World, FAR, 0.0);
    s
}

fn place(s: &Scene) -> DVec3 {
    s.me().position - FAR
}

#[test]
fn walks_and_runs_at_the_right_speed() {
    let mut s = scene();
    s.hold(W, 1.0);
    let from = place(&s);
    s.hold(W, 5.0);
    let v = (place(&s) - from) / 5.0;
    assert!((v - DVec3::new(0.0, 0.0, 1.6)).length() < 1e-6, "{v}");
    s.hold(WalkInput { run: true, ..W }, 1.0);
    assert!((s.me().velocity.z - 4.5).abs() < 1e-9);
    // D goes to the right, which is -x looking along +z
    s.hold(keys(0.0, 1.0), 1.0);
    assert!((s.me().velocity.x + 1.6).abs() < 1e-9);
    // both keys together are no faster
    s.hold(keys(1.0, -1.0), 1.0);
    assert!((s.me().velocity.length() - 1.6).abs() < 1e-9);
    s.hold(keys(0.0, 0.0), 0.5);
    let still = *s.me();
    s.hold(keys(0.0, 0.0), 5.0);
    assert_eq!(*s.me(), still, "somebody standing doesn't move by a hair");
    assert!(s.events.is_empty(), "{:?}", s.events);
}

#[test]
fn climbs_stairs_and_slopes_smoothly_but_no_wall() {
    let mut s = scene();
    let mut p = Vec::new();
    // stairs of 0.17 by 0.29, then a level, then a ramp of 30 degrees down
    for i in 0..12 {
        let (z, y) = (2.0 + 0.29 * f64::from(i), 0.17 * f64::from(i));
        wall(&mut p, (-1.0, z), (1.0, z), (y, y + 0.17));
        level(&mut p, (-1.0, 1.0), (z, z + 0.29), y + 0.17);
    }
    let (top, z) = (12.0 * 0.17, 2.0 + 12.0 * 0.29);
    level(&mut p, (-1.0, 1.0), (z, z + 2.0), top);
    let z = z + 2.0;
    let run = top / 30.0_f64.to_radians().tan();
    quad(
        &mut p,
        [
            [-1.0, top, z],
            [1.0, top, z],
            [1.0, 0.0, z + run],
            [-1.0, 0.0, z + run],
        ],
    );
    s.chunk(7, FAR, &p);
    let mut highest = 0.0_f64;
    s.hold(W, 0.3);
    let mut last_eye = s.me().eyes().position.y;
    let mut jerk = 0.0_f64;
    while place(&s).z < z + run + 1.0 {
        let was = place(&s).z;
        s.hold(W, DT);
        assert!(s.me().is_grounded(), "left the ground at {}", place(&s));
        assert!(place(&s).z > was + 0.01, "stuck at {}", place(&s));
        highest = highest.max(place(&s).y);
        let eye = s.me().eyes().position.y;
        jerk = jerk.max((eye - last_eye).abs());
        last_eye = eye;
    }
    assert!((highest - top).abs() < 0.03, "{highest}");
    assert!(place(&s).y.abs() < 1e-3);
    // 1.6 m/s up 30 degrees is 1.5 cm in a step; a stair at once would be 17
    assert!(jerk < 0.035, "the eyes jump by {jerk}");
}

#[test]
fn a_step_of_35_cm_is_taken_and_one_of_40_is_climbed_with_the_jump_key() {
    for (height, walks) in [(0.34, true), (0.40, false), (1.1, false)] {
        let mut s = scene();
        let mut p = Vec::new();
        block(&mut p, (-2.0, 2.0), (0.0, height), (2.0, 6.0));
        s.chunk(7, FAR, &p);
        s.hold(W, 3.0);
        assert_eq!(place(&s).y > height - 0.01, walks, "{height}: {}", place(&s));
        if !walks {
            assert!((place(&s).z - 1.78).abs() < 0.01, "{}", place(&s));
            s.hold(WalkInput { jump: true, ..W }, 2.0);
            assert!((place(&s).y - height).abs() < 0.01, "{height}: {}", place(&s));
            assert_eq!(s.count(|e| *e == WalkEvent::Climbed), 1);
        }
    }
    // 1.3 m is too high
    let mut s = scene();
    let mut p = Vec::new();
    block(&mut p, (-2.0, 2.0), (0.0, 1.3), (2.0, 6.0));
    s.chunk(7, FAR, &p);
    s.hold(W, 2.0);
    s.hold(WalkInput { jump: true, ..W }, 2.0);
    assert!(place(&s).y.abs() < 1e-6 && place(&s).z < 1.8, "{}", place(&s));
}

#[test]
fn ducks_under_a_beam_and_stands_up_behind_it() {
    let mut s = scene();
    let mut p = Vec::new();
    block(&mut p, (-3.0, 3.0), (1.6, 3.0), (2.0, 2.4));
    s.chunk(7, FAR, &p);
    let mut lowest = 9.0_f64;
    while place(&s).z < 4.0 && s.time < 6.0 {
        s.hold(W, DT);
        lowest = lowest.min(s.me().height);
    }
    assert!(place(&s).z >= 4.0, "{}", place(&s));
    assert!((1.4..1.6).contains(&lowest), "{lowest}");
    assert!((s.me().height - 1.75).abs() < 1e-9);
    // 1.4 m needs the crouch key
    let mut p = Vec::new();
    block(&mut p, (-3.0, 3.0), (1.3, 3.0), (8.0, 8.4));
    s.chunk(7, FAR, &p);
    s.hold(W, 5.0);
    assert!(place(&s).z < 8.0);
    s.hold(WalkInput { crouch: true, ..W }, 4.0);
    assert!(place(&s).z > 8.5, "{}", place(&s));
}

#[test]
fn a_jump_goes_up_a_third_of_a_metre_and_comes_back() {
    let mut s = scene();
    let mut top = 0.0_f64;
    for _ in 0..90 {
        // the key held down jumps once
        s.hold(
            WalkInput {
                jump: true,
                ..WalkInput::default()
            },
            DT,
        );
        top = top.max(place(&s).y);
    }
    assert!((top - 2.6 * 2.6 / (2.0 * 9.81)).abs() < 0.02, "{top}");
    assert_eq!(s.count(|e| *e == WalkEvent::Jumped), 1);
    assert_eq!(s.count(|e| matches!(e, WalkEvent::Landed { .. })), 1);
    assert_eq!(place(&s).y, 0.0);
    // under a low ceiling the head stops it
    let mut p = Vec::new();
    level(&mut p, (-3.0, 3.0), (-3.0, 3.0), 1.85);
    s.chunk(7, FAR, &p);
    let mut top = 0.0_f64;
    s.hold(WalkInput::default(), 0.1);
    for _ in 0..60 {
        s.hold(
            WalkInput {
                jump: true,
                ..WalkInput::default()
            },
            DT,
        );
        top = top.max(place(&s).y);
    }
    assert!((0.05..=0.1001).contains(&top), "{top}");
}

#[test]
fn falls_off_an_edge_and_through_nothing() {
    let mut s = scene();
    let mut p = Vec::new();
    level(&mut p, (-3.0, 3.0), (-3.0, 3.0), 60.0);
    s.chunk(7, FAR, &p);
    s.put(ME, Frame::World, FAR + DVec3::Y * 60.0, 0.0);
    s.hold(WalkInput { run: true, ..W }, 6.0);
    assert!(s.me().is_grounded() && place(&s).y == 0.0, "{}", place(&s));
    let speed = s.events.iter().find_map(|e| match e.1 {
        WalkEvent::Landed { speed } => Some(speed),
        _ => None,
    });
    let expected = (2.0 * 9.81 * 60.0_f64).sqrt();
    assert!((speed.unwrap() - expected).abs() < 0.3, "{speed:?} {expected}");
}

#[test]
fn where_the_ground_is_not_loaded_nobody_falls() {
    let mut s = scene();
    assert!(s.world.remove_chunk(1));
    s.hold(W, 3.0);
    assert!(place(&s).y.abs() < 0.01, "{}", place(&s));
    let mut p = Vec::new();
    level(&mut p, (-9.0, 9.0), (-9.0, 9.0), 0.0);
    s.chunk(1, FAR, &p);
    s.hold(W, 1.0);
    assert!(s.me().is_grounded());
}

#[test]
fn slides_down_what_is_too_steep_and_is_never_caught_in_a_ditch() {
    let mut s = scene();
    s.world.remove_chunk(1);
    let mut p = Vec::new();
    // 65 degrees down on both sides to the bottom at z = 5, y = -4
    let run = 4.0 / 65.0_f64.to_radians().tan();
    level(&mut p, (-9.0, 9.0), (-9.0, 5.0 - run), 0.0);
    level(&mut p, (-9.0, 9.0), (5.0 + run, 20.0), 0.0);
    for sign in [-1.0, 1.0] {
        let z = 5.0 + sign * run;
        quad(
            &mut p,
            [[-9.0, 0.0, z], [9.0, 0.0, z], [9.0, -4.0, 5.0], [-9.0, -4.0, 5.0]],
        );
    }
    s.chunk(1, FAR, &p);
    let bottom = s.hold_until(W, 6.0, |w| w.position.y - FAR.y < -3.6);
    assert!(bottom, "slid to the bottom: {}", place(&s));
    s.hold(WalkInput::default(), 1.0);
    assert!(s.me().is_grounded());
    let low = place(&s).y;
    let from = s.time;
    let out = s.hold_until(W, 60.0, |w| w.position.y - FAR.y > -0.01);
    assert!(out, "never got out of the ditch: {} from {low}", place(&s));
    assert!(
        s.time - from > 5.0,
        "nobody runs up 65 degrees: {}",
        s.time - from
    );
}

/// Whoever ends up under a table, by whatever accident, gets out by walking on.
#[test]
fn somebody_wedged_in_crawls_out() {
    let mut s = scene();
    let mut p = Vec::new();
    block(&mut p, (-1.0, 1.0), (0.8, 1.0), (-1.0, 1.0));
    block(&mut p, (-1.0, 1.0), (1.4, 2.0), (-1.0, 1.0));
    s.chunk(7, FAR, &p);
    assert!(
        s.hold_until(W, 8.0, |w| w.position.z - FAR.z > 1.5),
        "{:?}",
        s.me()
    );
    s.hold(WalkInput::default(), 1.0);
    assert!((s.me().height - 1.75).abs() < 1e-9 && s.me().is_grounded());
}

#[test]
fn a_house_with_rooms_has_no_way_through_its_walls() {
    let mut s = scene();
    let mut p = Vec::new();
    for (a, b) in [
        ((-3.0, -3.0), (3.0, -3.0)),
        ((3.0, -3.0), (3.0, 3.0)),
        ((3.0, 3.0), (-3.0, 3.0)),
        ((-3.0, 3.0), (-3.0, -3.0)),
        // walls which meet sharply
        ((-3.0, 0.0), (0.0, 3.0)),
        ((-3.0, 1.0), (1.0, 3.0)),
    ] {
        wall(&mut p, a, b, (0.0, 2.5));
    }
    s.chunk(7, FAR, &p);
    let mut rng = rsz_core::Rng::named(3, "house");
    for _ in 0..400 {
        let input = WalkInput {
            turn: rng.range(-2.0, 2.0) as f32,
            run: rng.unit() < 0.8,
            jump: rng.unit() < 0.2,
            ..W
        };
        s.hold(input, DT);
        s.hold(WalkInput { turn: 0.0, ..input }, 0.4);
        let at = place(&s);
        // 0.15 m from the wall for somebody who has turned sideways in a sharp corner
        assert!(at.x.abs() < 2.851 && at.z.abs() < 2.851 && at.y > -0.001, "{at}");
    }
}

#[test]
fn a_ladder_of_the_scenery() {
    let mut s = scene();
    let mut p = Vec::new();
    block(&mut p, (-1.0, 1.0), (0.0, 5.0), (3.0, 5.0));
    s.chunk(7, FAR, &p);
    s.world.set_ladders(vec![vehicle::Ladder {
        name: "signal box".into(),
        bottom: FAR + DVec3::new(0.0, 0.2, 2.75),
        top: FAR + DVec3::new(0.0, 5.0, 3.4),
        facing: DVec2::Y,
        opening: None,
    }]);
    let up = s.hold_until(W, 12.0, |w| w.position.y - FAR.y > 4.99 && w.is_grounded());
    assert!(up, "{}", place(&s));
    assert!(s.time > 5.0, "five metres of a ladder take a while");
    assert_eq!(s.count(|e| *e == WalkEvent::LadderLeft), 1);
}
