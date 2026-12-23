// SPDX-License-Identifier: MPL-2.0
//! In, out of and through a train, standing and moving.

use crate::coach::*;
use crate::scene::*;
use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::{End, Frame, Pose, VehicleId, WalkerId};
use rsz_walk::vehicle::Side;
use rsz_walk::*;
use std::collections::BTreeMap;

pub const FAR: DVec3 = DVec3::new(64_321.5, 180.0, -91_234.25);
pub const FIRST: Frame = Frame::Vehicle(VehicleId(1));

/// A train of coaches at a platform with the doors on that side open.
fn station(platform: f64, coaches: u32) -> Scene {
    let mut s = Scene::new(FAR, -0.2);
    if platform > 0.0 {
        s.platform(FAR, platform);
    }
    s.train(FAR, &coach(), coaches);
    for i in 0..coaches {
        s.world.set_side_doors(VehicleId(i + 1), Side::Left, 1.0);
    }
    s
}

fn yaw_to(x: f64, z: f64) -> f64 {
    x.atan2(z)
}

#[test]
fn from_the_platform_through_the_door_and_back() {
    for height in [0.55, 0.76, 0.96, 1.2] {
        let mut s = station(height, 1);
        s.put(
            ME,
            Frame::World,
            FAR + DVec3::new(3.5, height, 11.0),
            yaw_to(-1.0, 0.0),
        );
        let start = s.time;
        assert!(
            s.hold_until(W, 5.0, |w| w.frame == FIRST && w.position.x < 0.3),
            "platform {height}: {:?}",
            s.me()
        );
        assert!(s.time - start < 3.5, "platform {height} took {}", s.time - start);
        assert!((s.me().position.y - FLOOR).abs() < 0.03, "{:?}", s.me());
        println!("{height} {:?}", s.events);
        assert_eq!(s.frames(), 1, "no flicker: {:?}", s.events);
        s.face(DVec2::X);
        assert!(s.hold_until(W, 5.0, |w| {
            w.frame == Frame::World && w.position.x - FAR.x > 2.5
        }));
        assert_eq!(s.frames(), 2, "platform {height}: {:?}", s.events);
        assert!((s.me().position.y - FAR.y - height).abs() < 0.01);
    }
}

#[test]
fn position_and_eyes_go_on_without_a_jump_through_a_door() {
    let mut s = station(0.76, 1);
    // the track is canted, so the coach leans, and the frames differ in more than their origin
    let mut m = *s.world.vehicle(TRAIN).unwrap().motion();
    m.pose.rotation = DQuat::from_rotation_y(0.3) * DQuat::from_rotation_z(0.08);
    s.world.set_motion(TRAIN, m);
    let start = m.pose.to_parent(DVec3::new(3.0, 0.0, 11.0));
    s.put(
        ME,
        Frame::World,
        DVec3::new(start.x, FAR.y + 0.76, start.z),
        0.3 - 1.57,
    );
    let mut last = s.me().eyes_in_world(&s.world).unwrap();
    let mut changed = false;
    for _ in 0..200 {
        s.hold(W, DT);
        let now = s.me().eyes_in_world(&s.world).unwrap();
        assert!(
            now.position.distance(last.position) < 0.055,
            "the eyes jump by {} at {:?}",
            now.position.distance(last.position),
            s.me()
        );
        assert!(now.rotation.angle_between(last.rotation) < 0.02);
        last = now;
        changed |= s.me().frame == FIRST;
    }
    assert!(changed && s.me().position.x < 0.5, "{:?}", s.me());
}

#[test]
fn somebody_who_stops_on_the_edge_does_not_flicker() {
    let mut s = station(1.2, 1);
    s.put(
        ME,
        Frame::World,
        FAR + DVec3::new(2.4, 1.2, 11.0),
        yaw_to(-1.0, 0.0),
    );
    let mut most = 0;
    // stops, sways and steps back and forth over the gap by less than a foot
    for i in 0..120 {
        s.hold(W, DT);
        let before = s.frames();
        for k in 0..40 {
            s.hold(keys(if (k / 2) % 2 == 0 { 0.3 } else { -0.3 }, 0.0), DT);
        }
        most = most.max(s.frames() - before);
        if i > 100 && s.me().position.x < 0.5 {
            break;
        }
    }
    assert!(most <= 1, "changed the frame {most} times in one spot");
}

#[test]
fn up_the_steps_from_the_ballast() {
    let mut s = station(0.0, 1);
    s.put(
        ME,
        Frame::World,
        FAR + DVec3::new(3.0, -0.2, 11.0),
        yaw_to(-1.0, 0.0),
    );
    let up = s.hold_until(W, 12.0, |w| {
        w.frame == FIRST && w.is_grounded() && w.position.y > 1.15
    });
    assert!(up, "{:?} {:?}", s.me(), s.events);
    // and down again, walking backwards off the edge of the floor or forwards
    s.walk_to(&[DVec2::new(0.6, 11.0)], false);
    s.face(DVec2::X);
    let down = s.hold_until(W, 12.0, |w| w.frame == Frame::World && w.is_grounded());
    assert!(down, "{:?} {:?}", s.me(), s.events);
    assert!((s.me().position.y - (FAR.y - 0.2)).abs() < 0.01, "{:?}", s.me());
    // with the doors shut there is no way in
    let mut s = station(0.0, 1);
    s.world.set_side_doors(TRAIN, Side::Left, 0.0);
    s.put(
        ME,
        Frame::World,
        FAR + DVec3::new(3.0, -0.2, 11.0),
        yaw_to(-1.0, 0.0),
    );
    s.hold(WalkInput { jump: true, ..W }, 1.0);
    s.hold(W, 5.0);
    assert!(s.me().position.x - FAR.x > 1.3, "{:?}", s.me());
}

/// Through three coaches from one end to the other: 74 m with two gangways.
#[test]
fn through_the_whole_train_at_160_in_a_curve() {
    let mut s = station(0.0, 3);
    for i in 0..3 {
        s.world.set_side_doors(VehicleId(i + 1), Side::Left, 0.0);
    }
    let radius = 1200.0;
    let speed = 160.0 / 3.6;
    let cant = 0.10;
    // the coaches are chords of the curve: the middle of each at its own angle
    let set = |s: &mut Scene, time: f64| {
        for i in 0..3_u32 {
            let along = speed * time - f64::from(i) * 24.72;
            let angle = along / radius;
            let center = FAR + DVec3::X * radius;
            let sway = 0.01 * (time * 7.0 + f64::from(i)).sin();
            let position = center + DVec3::new(-angle.cos() * radius, sway, angle.sin() * radius);
            let rotation = DQuat::from_rotation_y(angle)
                * DQuat::from_rotation_z(-cant + 0.01 * (time * 5.0 + f64::from(i) * 2.0).sin());
            s.world.set_motion(
                VehicleId(i + 1),
                VehicleMotion {
                    pose: Pose { position, rotation },
                    velocity: DVec3::new(angle.sin(), 0.0, angle.cos()) * speed,
                    angular_velocity: DVec3::Y * (speed / radius),
                    acceleration: DVec3::new(angle.cos(), 0.0, -angle.sin()) * (speed * speed / radius),
                },
            );
        }
    };
    set(&mut s, 0.0);
    s.put(
        ME,
        FIRST,
        DVec3::new(0.0, FLOOR + 0.01, 11.0),
        std::f64::consts::PI,
    );
    // somebody else just stands there
    let other = WalkerId(2);
    s.put(other, FIRST, DVec3::new(0.8, f64::from(FLOOR as f32), 8.6), 0.0);
    let still = *s.people.get(other).unwrap();
    let mut last: Option<Pose> = None;
    let mut time = 0.0;
    while !(s.me().frame == Frame::Vehicle(VehicleId(3)) && s.me().position.z < -10.5) {
        time += DT;
        assert!(time < 90.0, "stuck at {:?}", s.me());
        set(&mut s, time);
        // keeps to the middle, as somebody looking where they go does
        let me = *s.me();
        s.face(DVec2::new(-me.position.x, -1.0));
        s.step(&BTreeMap::from([(ME, W)]));
        let me = *s.me();
        assert!(me.is_grounded(), "fell at {me:?}");
        assert!(me.position.x.abs() < 1.2, "{me:?}");
        let v = s.world.vehicle(match me.frame {
            Frame::Vehicle(v) => v,
            Frame::World => panic!("out of the train at {me:?}"),
        });
        let eyes = me.eyes();
        if let (Some(last), Some(_)) = (last, v)
            && s.frames() == 0
        {
            assert!(eyes.position.distance(last.position) < 0.05, "{me:?}");
        }
        last = Some(eyes);
    }
    assert_eq!(s.frames(), 2, "once at each gangway: {:?}", s.events);
    assert!(time < 60.0, "{time}");
    assert_eq!(*s.people.get(other).unwrap(), still, "nothing shakes at speed");
}

#[test]
fn braking_hard_makes_people_step_but_never_fall_or_leave() {
    let mut s = station(0.0, 1);
    s.world.set_side_doors(TRAIN, Side::Left, 0.0);
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, 8.6), 0.0);
    let brake = |s: &mut Scene, a: f64| {
        let mut m = *s.world.vehicle(TRAIN).unwrap().motion();
        m.acceleration = DVec3::Z * a;
        s.world.set_motion(TRAIN, m);
    };
    brake(&mut s, -0.9);
    s.hold(WalkInput::default(), 3.0);
    assert_eq!(s.me().position.z, 8.6, "a service brake moves nobody");
    brake(&mut s, -2.8);
    s.hold(WalkInput::default(), 1.0);
    let went = s.me().position.z - 8.6;
    assert!((0.1..0.6).contains(&went), "{went}");
    assert!(s.me().is_grounded());
    // a seat holds
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, 8.6), 0.0);
}

#[test]
fn jumping_off_a_moving_train_keeps_its_speed() {
    let mut s = station(0.0, 1);
    s.put(ME, FIRST, DVec3::new(0.3, FLOOR, 11.0), yaw_to(1.0, 0.0));
    let v = DVec3::Z * 8.0;
    s.roll(v, 0.0);
    let mut last = s.me().feet_in_world(&s.world).unwrap();
    let mut out = false;
    for _ in 0..240 {
        s.roll(v, DT);
        s.step(&BTreeMap::from([(ME, WalkInput { run: !out, ..W })]));
        let now = s.me().feet_in_world(&s.world).unwrap();
        assert!(
            now.distance(last) < 0.35,
            "a jump of {} at {:?}",
            now.distance(last),
            s.me()
        );
        if !out && s.me().frame == Frame::World {
            out = true;
            assert!(s.me().velocity.z > 6.0, "{:?}", s.me());
        }
        last = now;
    }
    assert!(out && s.me().is_grounded(), "{:?}", s.me());
    assert!(s.me().velocity.length() < 2.0, "comes to a stand: {:?}", s.me());
    assert_eq!(s.count(|e| matches!(e, WalkEvent::Struck { .. })), 0);
}

#[test]
fn a_closing_door_pushes_people_out_and_never_through() {
    for (x, inside) in [(1.30, true), (1.36, true), (1.44, false), (1.5, false)] {
        for along in [-0.22, -0.1, 0.0, 0.2] {
            let mut s = station(0.55, 1);
            s.put(ME, FIRST, DVec3::new(x, 0.55, 11.0 + along), 0.0);
            s.hold(WalkInput::default(), 0.1);
            let mut fastest = 0.0_f64;
            for i in 0..180 {
                s.world
                    .set_side_doors(TRAIN, Side::Left, 1.0 - f64::from(i) / 120.0);
                let before = s.me().feet_in_world(&s.world).unwrap();
                s.step(&BTreeMap::new());
                let after = s.me().feet_in_world(&s.world).unwrap();
                let moved = after - before;
                fastest = fastest.max(moved.x.hypot(moved.z) / DT);
            }
            let p = s.me().feet_in_world(&s.world).unwrap() - FAR;
            assert_eq!(p.x < 1.4, inside, "from {x}: {p}");
            assert!((p.x - 1.4).abs() > 0.215, "still in the door: {p}");
            assert!(fastest < 2.5, "thrown at {fastest} m/s");
        }
    }
}

#[test]
fn a_sitting_passenger_and_the_exclusive_seat() {
    let mut s = station(0.0, 1);
    let walk = coach();
    let (number, seat) = walk
        .seats
        .iter()
        .enumerate()
        .find(|(_, s)| s.position.x > 0.3 && s.position.z > 1.0)
        .unwrap();
    let seat_ref = SeatRef {
        vehicle: TRAIN,
        seat: number as u16,
    };
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, seat.position.z + 0.1), 1.2);
    let other = WalkerId(5);
    s.put(other, FIRST, DVec3::new(0.0, FLOOR, seat.position.z - 0.6), 1.2);
    let sit = WalkInput {
        action: Some(WalkAction::Sit(seat_ref)),
        ..WalkInput::default()
    };
    // both want it in the same step
    s.step(&BTreeMap::from([(ME, sit), (other, sit)]));
    s.hold(WalkInput::default(), 1.5);
    assert_eq!(s.me().mode, Mode::Sitting(seat_ref));
    assert!(s.people.get(other).unwrap().is_grounded());
    let eyes = s.me().eyes();
    assert!(
        (eyes.position.y - seat.position.y - seat.eye).abs() < 1e-3,
        "{eyes:?}"
    );
    // W does nothing to somebody sitting: these keys drive the train
    s.hold(W, 1.0);
    assert_eq!(s.me().position, seat.position);
    s.step(&BTreeMap::from([(other, sit)]));
    assert!(s.people.get(other).unwrap().is_grounded(), "taken");
    let stand = WalkInput {
        action: Some(WalkAction::Stand),
        ..WalkInput::default()
    };
    s.step(&BTreeMap::from([(ME, stand)]));
    s.hold(WalkInput::default(), 1.0);
    assert!(s.me().is_grounded(), "{:?}", s.me());
    s.walk_to(&[DVec2::new(0.0, 8.7)], false);
    // too far away now
    s.step(&BTreeMap::from([(ME, sit)]));
    assert!(s.me().is_grounded());
}

#[test]
fn hit_by_a_train() {
    let mut s = station(0.0, 1);
    s.put(ME, Frame::World, FAR + DVec3::new(0.3, -0.2, 30.0), 0.0);
    let v = DVec3::Z * 25.0;
    for _ in 0..180 {
        s.roll(v, DT);
        s.step(&BTreeMap::new());
    }
    let hits: Vec<f64> = s
        .events
        .iter()
        .filter_map(|e| match e.1 {
            WalkEvent::Struck { speed, .. } => Some(speed),
            _ => None,
        })
        .collect();
    assert_eq!(hits.len(), 1, "{:?}", s.events);
    assert!((hits[0] - 25.0).abs() < 0.1);
    let p = s.me().position - FAR;
    assert!(p.x > 1.5, "beside the track: {p}");
    // and somebody on the platform isn't touched, nor by anything invisible
    let mut s = station(0.55, 1);
    s.put(ME, Frame::World, FAR + DVec3::new(1.95, 0.55, 40.0), 0.0);
    for _ in 0..240 {
        s.roll(v, DT);
        s.step(&BTreeMap::new());
    }
    assert!(s.events.is_empty(), "{:?}", s.events);
    let moved = s.me().position - FAR - DVec3::new(1.95, 0.55, 40.0);
    assert!(moved.length() < 0.05, "{moved}");
}

#[test]
fn uncoupled_the_gangway_is_shut() {
    let mut s = station(0.0, 2);
    s.world.uncouple(VehicleId(1), End::Rear);
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, -10.0), std::f64::consts::PI);
    s.hold(W, 5.0);
    assert_eq!(s.me().frame, FIRST);
    assert!(s.me().position.z > -11.9, "{:?}", s.me());
    assert!(
        s.world
            .couple((VehicleId(1), End::Rear), (VehicleId(2), End::Front))
    );
    s.hold(W, 5.0);
    assert_eq!(s.me().frame, Frame::Vehicle(VehicleId(2)));
}

#[test]
fn a_vehicle_taken_away_leaves_its_people() {
    let mut s = station(0.0, 1);
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, 5.0), 0.0);
    s.people.leave_vehicle(TRAIN, &s.world);
    s.world.remove_vehicle(TRAIN);
    s.hold(WalkInput::default(), 2.0);
    let p = s.me().position - FAR;
    assert!(
        s.me().is_grounded() && (p - DVec3::new(0.0, -0.2, 5.0)).length() < 0.01,
        "{p}"
    );
    // forgotten in a vehicle which is gone, nothing moves and it is said
    s.put(ME, FIRST, DVec3::ZERO, 0.0);
    s.hold(W, DT);
    assert_eq!(s.events.last().unwrap().1, WalkEvent::Lost);
}
