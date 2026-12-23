// SPDX-License-Identifier: MPL-2.0
//! Long walks of people who press the keys at random. Whatever they do, some things never happen.

use crate::coach::*;
use crate::scene::*;
use proptest::prelude::*;
use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{Frame, Pose, Rng, VehicleId, WalkerId};
use rsz_walk::vehicle::{Side, VehicleWalk};
use rsz_walk::*;
use std::collections::BTreeMap;
use std::sync::Arc;

const FAR: DVec3 = DVec3::new(-40_321.5, 55.0, 71_234.25);

/// Holds some keys for a while, then others.
pub struct Fidget {
    rng: Rng,
    input: WalkInput,
    left: u32,
}

impl Fidget {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::named(seed, "fidget"),
            input: WalkInput::default(),
            left: 0,
        }
    }

    pub fn next(&mut self, seats: u16) -> WalkInput {
        let r = &mut self.rng;
        if self.left == 0 {
            self.left = r.range(3.0, 90.0) as u32;
            self.input = WalkInput {
                forward: [1.0, 1.0, 1.0, 0.0, -1.0, 0.4][r.range(0.0, 6.0) as usize],
                right: [0.0, 0.0, 1.0, -1.0][r.range(0.0, 4.0) as usize],
                turn: 0.0,
                raise: r.range(-0.1, 0.1) as f32,
                run: r.unit() < 0.5,
                jump: r.unit() < 0.25,
                crouch: r.unit() < 0.1,
                action: None,
            };
        }
        self.left -= 1;
        let action = match r.unit() {
            u if u < 0.004 && seats > 0 => Some(WalkAction::Sit(SeatRef {
                vehicle: TRAIN,
                seat: r.range(0.0, f64::from(seats)) as u16,
            })),
            u if u < 0.01 => Some(WalkAction::Stand),
            _ => None,
        };
        WalkInput {
            turn: if r.unit() < 0.3 {
                r.range(-0.5, 0.5) as f32
            } else {
                0.0
            },
            action,
            ..self.input
        }
    }
}

fn check(w: &Walker) {
    let all = [
        w.position.x,
        w.position.y,
        w.position.z,
        w.velocity.length(),
        w.yaw,
        w.pitch,
        w.height,
        w.eye,
        w.sway.length(),
        w.tilt.length(),
    ];
    assert!(all.iter().all(|v| v.is_finite()), "{w:?}");
}

/// Somebody shut in a coach which rolls, brakes and leans, for some minutes.
fn shut_in(walk: &Arc<VehicleWalk>, seed: u64, steps: usize) -> f64 {
    let mut s = Scene::new(FAR, 0.0);
    s.vehicle(TRAIN, walk.clone(), at(FAR.x, FAR.y, FAR.z, 0.7));
    let mut rng = Rng::named(seed, "start");
    let places = walk.places();
    let start = places.get((rng.unit() * places.len() as f64) as usize).copied();
    let Some(start) = start.filter(|p| walk.grid.is_inside(*p)) else {
        return 0.0;
    };
    s.put(ME, Frame::Vehicle(TRAIN), start, rng.range(-3.0, 3.0));
    let mut fidget = Fidget::new(seed);
    let mut reached = (start.z, start.z);
    let (mut last, mut still) = (start, 0);
    for i in 0..steps {
        let t = i as f64 * DT;
        let mut m = *s.world.vehicle(TRAIN).unwrap().motion();
        m.velocity = DVec3::new(30.0, 0.0, 32.0);
        m.pose = Pose {
            position: m.pose.position + m.velocity * DT,
            rotation: DQuat::from_rotation_y(0.7 + 0.1 * (t * 0.1).sin())
                * DQuat::from_rotation_z(0.08 * (t * 0.3).sin()),
        };
        m.acceleration = DVec3::new(2.5 * (t * 0.7).sin(), 0.0, 2.5 * (t * 0.5).cos());
        s.world.set_motion(TRAIN, m);
        let input = fidget.next(walk.seats.len() as u16);
        s.step(&BTreeMap::from([(ME, input)]));
        let me = *s.me();
        check(&me);
        assert_eq!(me.frame, Frame::Vehicle(TRAIN), "left the coach: {me:?}");
        let p = me.position;
        assert!(p.x.abs() < SIDE && p.z.abs() < HALF, "outside: {me:?}");
        assert!(p.y > 0.5 && p.y < FLOOR + 2.2, "not on the floor: {me:?}");
        reached = (reached.0.min(p.z), reached.1.max(p.z));
        // nobody is stuck: trying to go somewhere for long gets one somewhere
        let trying = input.forward != 0.0 && me.seat().is_none();
        still = if trying && p.distance(last) < 0.002 {
            still + 1
        } else {
            0
        };
        assert!(still < 400, "stuck at {me:?}");
        last = p;
    }
    assert_eq!(
        s.count(|e| matches!(e, WalkEvent::Rescued | WalkEvent::Lost)),
        0,
        "{:?}",
        s.events
    );
    reached.1 - reached.0
}

#[test]
fn nobody_gets_out_of_a_closed_coach() {
    let far: Vec<f64> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..4)
            .map(|k| {
                scope.spawn(move || {
                    (0..6)
                        .map(|i| shut_in(&coach(), 100 + k * 10 + i, 15_000))
                        .fold(0.0, f64::max)
                })
            })
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert!(far.iter().all(|f| *f > 8.0), "they did get around: {far:?}");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    /// The same in a coach whose models lack a part of their triangles, as those of the game do.
    #[test]
    fn nor_out_of_one_with_holes(seed in 0_u64..1_000_000, missing in 0.0_f64..0.25) {
        let mut model = coach_model();
        let mut rng = Rng::named(seed, "holes");
        for (name, _, points) in &mut model.parts {
            // the doors are known, and somewhere there has to be a floor
            if !name.starts_with("door") {
                let kept: Vec<[f32; 3]> = points
                    .chunks(3)
                    .filter(|_| rng.unit() >= missing)
                    .flatten()
                    .copied()
                    .collect();
                *points = kept;
            }
        }
        let (walk, _) = model.build(&coach_hints(), "");
        let walk = Arc::new(walk);
        if !walk.grid.is_empty() {
            for i in 0..3 {
                shut_in(&walk, seed + i, 3_000);
            }
        }
    }

    /// Two trains, a platform, doors which open and close, gangways, and people all over.
    #[test]
    fn a_busy_station(seed in 0_u64..1_000_000) {
        busy(seed, 2_000);
    }
}

fn busy(seed: u64, steps: usize) -> Vec<Walker> {
    let mut s = Scene::new(FAR, -0.2);
    s.platform(FAR, 0.76);
    s.train(FAR, &coach(), 2);
    let mut rng = Rng::named(seed, "busy");
    let people: Vec<WalkerId> = (0..12).map(WalkerId).collect();
    for id in &people {
        if id.0 % 2 == 0 {
            let p = FAR + DVec3::new(rng.range(2.0, 5.5), 0.76, rng.range(-15.0, 15.0));
            s.put(*id, Frame::World, p, rng.range(-3.0, 3.0));
        } else {
            let p = coach().place_for(rng.range(0.0, 1e6) as usize).unwrap();
            s.put(
                *id,
                Frame::Vehicle(VehicleId(1 + id.0 % 4 / 2)),
                p,
                rng.range(-3.0, 3.0),
            );
        }
    }
    let mut fidgets: Vec<Fidget> = people
        .iter()
        .map(|id| Fidget::new(seed * 64 + u64::from(id.0)))
        .collect();
    let mut speed = 0.0_f64;
    for i in 0..steps {
        let t = i as f64 * DT;
        let open = ((t * 0.5).sin() * 1.5 + 0.5).clamp(0.0, 1.0);
        for v in [1, 2] {
            s.world.set_side_doors(VehicleId(v), Side::Left, open);
        }
        speed = (speed + 0.8 * DT * (t * 0.2).cos()).max(0.0);
        s.roll(DVec3::Z * speed, DT);
        let inputs = people
            .iter()
            .zip(&mut fidgets)
            .map(|(id, f)| (*id, f.next(44)))
            .collect();
        s.step(&inputs);
        for (_, w) in s.people.iter() {
            check(w);
            let p = w.feet_in_world(&s.world).unwrap() - FAR;
            assert!(p.y > -0.25, "through the ground: {p} {w:?}");
        }
    }
    s.people.iter().map(|(_, w)| *w).collect()
}

#[test]
fn the_same_keys_lead_to_the_same_place() {
    let (a, b) = (busy(77, 1_500), busy(77, 1_500));
    assert_eq!(a, b, "bit by bit");
    assert_ne!(a, busy(78, 1_500));
}
