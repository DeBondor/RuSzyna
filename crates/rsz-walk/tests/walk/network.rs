// SPDX-License-Identifier: MPL-2.0
//! Two computers: one walks, the other checks and shows.

use crate::coach::*;
use crate::scene::*;
use crate::train::{FAR, FIRST};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Frame, Rng, VehicleId, WalkerId};
use rsz_walk::remote::DELAY;
use rsz_walk::vehicle::Side;
use rsz_walk::*;
use std::collections::BTreeMap;

/// The state as it comes out at the other side.
fn sent(w: &Walker) -> WalkState {
    let mut bytes = Vec::new();
    w.state().write(&mut bytes);
    assert!(bytes.len() <= 26, "{}", bytes.len());
    WalkState::read(&bytes).unwrap().0
}

fn station(coaches: u32) -> Scene {
    let mut s = Scene::new(FAR, -0.2);
    s.platform(FAR, 0.76);
    s.train(FAR, &coach(), coaches);
    for i in 0..coaches {
        s.world.set_side_doors(VehicleId(i + 1), Side::Left, 1.0);
    }
    s
}

/// Somebody gets on, walks into the next coach and gets off while the train rolls; the host believes all of it, and others
/// see them move evenly.
#[test]
fn a_walk_is_believed_and_shown_smoothly() {
    let mut s = station(2);
    s.put(
        ME,
        Frame::World,
        FAR + DVec3::new(3.5, 0.76, 11.0),
        -std::f64::consts::FRAC_PI_2,
    );
    let body = Body::default();
    let mut host = Checker::new(s.me().state());
    let mut seen = Remote::new();
    let mut rng = Rng::named(4, "loss");
    let way = [
        DVec2::new(0.0, 11.0),
        DVec2::new(0.0, 4.0),
        DVec2::new(0.0, 11.0),
        DVec2::new(3.0, 11.0),
    ];
    let mut goal = 0;
    let (mut last, mut frames, mut checks) = (None::<DVec3>, Vec::new(), 0);
    let mut speed = 0.0_f64;
    for i in 0..(40.0 / DT) as usize {
        let now = i as f64 * DT;
        if s.me().frame != Frame::World || goal > 0 {
            speed = (speed + 0.3 * DT).min(3.0);
        }
        s.roll(DVec3::Z * speed, DT);
        let input = if goal < way.len() {
            let to = way[goal] - DVec2::new(s.me().position.x, s.me().position.z);
            let to = if s.me().frame == Frame::World {
                DVec2::new(-1.0, 0.0)
            } else {
                to
            };
            if to.length() < 0.2 {
                goal += 1;
            }
            s.face(to);
            W
        } else {
            WalkInput::default()
        };
        s.step(&BTreeMap::from([(ME, input)]));
        // 20 times a second, and a tenth of it is lost
        if i % 3 == 0 {
            let state = sent(s.me());
            let dt = 3.0 * DT;
            assert_eq!(
                host.check(&state, dt, &s.world, &body),
                Ok(()),
                "at {now}: {state:?}"
            );
            checks += 1;
            if rng.unit() > 0.1 {
                seen.push(now, state);
            }
        }
        if let Some(shown) = seen.sample(now, DELAY, &s.world) {
            if frames.last() != Some(&shown.frame) {
                frames.push(shown.frame);
            }
            let at = s.world.pose(shown.frame).unwrap().to_parent(shown.position);
            if let Some(last) = last {
                // nobody is seen faster than they go, with the train under them
                let v = (at - last).length() / DT;
                assert!(v < speed + 4.0, "a jump of {v} m/s at {now}: {shown:?}");
            }
            last = Some(at);
        }
        if goal == way.len() - 1 && s.me().frame == Frame::World {
            goal += 1;
        }
    }
    assert!(checks > 700);
    assert_eq!(frames, [Frame::World, FIRST, Frame::World], "{:?}", s.events);
}

#[test]
fn the_host_refuses_what_cannot_be() {
    let mut s = station(1);
    s.world.set_side_doors(TRAIN, Side::Left, 0.0);
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, 5.0), 0.0);
    let (start, body) = (s.me().state(), Body::default());
    let check = |state: WalkState, dt: f64| Checker::new(start).check(&state, dt, &s.world, &body);
    assert_eq!(check(start, 0.05), Ok(()));
    let at = |p: DVec3| WalkState { position: p, ..start };
    let step = DVec3::new(0.0, FLOOR, 5.2);
    assert_eq!(check(at(step), 0.05), Ok(()));
    assert!(matches!(
        check(at(DVec3::new(0.0, FLOOR, -8.0)), 0.05),
        Err(Refusal::TooFast { .. })
    ));
    assert!(matches!(
        check(at(DVec3::new(0.0, FLOOR + 3.0, 5.0)), 0.05),
        Err(Refusal::TooFast { .. })
    ));
    assert_eq!(check(at(DVec3::NAN), 0.05), Err(Refusal::NotNumbers));
    let elsewhere = WalkState {
        frame: Frame::Vehicle(VehicleId(77)),
        ..start
    };
    assert_eq!(check(elsewhere, 0.05), Err(Refusal::NoVehicle(77)));
    let seated = |n| WalkState {
        posture: Posture::Sitting(n),
        ..start
    };
    assert_eq!(check(seated(1), 0.05), Err(Refusal::OutOfReach(1)));
    assert_eq!(check(seated(9999), 0.05), Err(Refusal::OutOfReach(9999)));
    // through the partition, and through the shut door
    let wall = |a: DVec3, b: DVec3| {
        let mut c = Checker::new(at(a));
        c.check(&at(b), 0.05, &s.world, &body)
    };
    let (this, that) = (DVec3::new(0.8, FLOOR, 9.2), DVec3::new(0.8, FLOOR, 9.7));
    assert_eq!(wall(this, that), Err(Refusal::ThroughWall));
    let (inside, outside) = (DVec3::new(1.2, FLOOR, 11.0), DVec3::new(1.65, FLOOR, 11.0));
    assert_eq!(wall(inside, outside), Err(Refusal::ThroughWall));
    // twice the speed of a runner is noticed after a while, not at the first late packet
    let mut c = Checker::new(at(DVec3::new(0.0, FLOOR, -8.0)));
    let refused = (1..40).position(|i| {
        let z = -8.0 + 0.4 * f64::from(i);
        c.check(&at(DVec3::new(0.0, FLOOR, z)), 0.05, &s.world, &body)
            .is_err()
    });
    assert!(refused.is_some_and(|i| i > 3), "{refused:?}");
}

/// Everything a busy random walk does passes the check: an honest player is never sent back.
#[test]
fn honest_people_are_believed() {
    for seed in 0..6 {
        let mut s = station(2);
        let mut rng = Rng::named(seed, "honest");
        let start = coach().place_for(rng.range(0.0, 1e6) as usize).unwrap();
        s.put(ME, FIRST, start, 0.0);
        let mut host = Checker::new(s.me().state());
        let mut fidget = crate::random::Fidget::new(seed + 900);
        let body = Body::default();
        let mut speed = 0.0_f64;
        for i in 0..6_000 {
            speed = (speed + 1.0 * DT).min(8.0);
            s.roll(DVec3::Z * speed, DT);
            s.step(&BTreeMap::from([(ME, fidget.next(44))]));
            if i % 3 == 0 {
                let state = sent(s.me());
                let answer = host.check(&state, 3.0 * DT, &s.world, &body);
                assert_eq!(answer, Ok(()), "{seed} {i}: {:?}\n{state:?}", host.last());
            }
        }
    }
}

#[test]
fn guests_are_walked_around_and_keep_their_seats() {
    let mut s = station(1);
    let body = Body::default();
    let guest = WalkerId(50);
    let in_the_way = Walker::new(FIRST, DVec3::new(0.0, FLOOR, 6.0), 0.0, &body);
    assert!(s.people.set_guest(guest, &in_the_way.state()));
    s.put(ME, FIRST, DVec3::new(0.0, FLOOR, 4.0), 0.0);
    s.step(&BTreeMap::from([(guest, W), (ME, W)]));
    assert_eq!(s.people.get(guest).unwrap().position, in_the_way.position);
    s.hold(W, 0.9);
    assert!(s.me().position.z < 5.8, "stopped by the guest");
    // I have the seat
    let seat = SeatRef {
        vehicle: TRAIN,
        seat: 0,
    };
    let mut sitting = *s.me();
    sitting.position = s.world.seat(seat).unwrap().position;
    sitting.mode = Mode::Sitting(seat);
    s.people.insert(ME, sitting);
    assert!(!s.people.set_guest(guest, &sitting.state()));
    assert_eq!(s.people.get(guest).unwrap().position, in_the_way.position);
}
