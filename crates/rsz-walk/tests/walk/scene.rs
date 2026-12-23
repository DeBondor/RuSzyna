// SPDX-License-Identifier: MPL-2.0
//! A stage for one or more people: ground, vehicles, and the keys pressed for some time.

use crate::coach::{at, level, wall};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame, Pose, VehicleId, WalkerId};
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::Surface;
use rsz_walk::*;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const DT: f64 = 1.0 / 60.0;
pub const ME: WalkerId = WalkerId(1);

pub struct Scene {
    pub world: WalkWorld,
    pub people: People,
    pub events: Vec<(WalkerId, WalkEvent)>,
    pub time: f64,
}

/// Keys.
pub fn keys(forward: f32, right: f32) -> WalkInput {
    WalkInput {
        forward,
        right,
        ..WalkInput::default()
    }
}

pub const W: WalkInput = WalkInput {
    forward: 1.0,
    right: 0.0,
    turn: 0.0,
    raise: 0.0,
    run: false,
    jump: false,
    crouch: false,
    action: None,
};

impl Scene {
    /// Level ground at a height, 400 m each way, around an origin far from that of the world.
    pub fn new(origin: DVec3, ground: f64) -> Self {
        let mut points = Vec::new();
        let n = 200.0;
        level(&mut points, (-n, n), (-n, n), ground);
        let mut s = Self {
            world: WalkWorld::new(),
            people: People::default(),
            events: Vec::new(),
            time: 0.0,
        };
        s.chunk(1, origin, &points);
        s
    }

    pub fn chunk(&mut self, id: u64, origin: DVec3, points: &[[f32; 3]]) {
        let indices: Vec<u32> = (0..points.len() as u32).collect();
        self.world.add_chunk(
            id,
            Arc::new(GroundChunk::from_indexed(
                origin,
                points,
                &indices,
                Surface::Floor,
            )),
        );
    }

    /// A platform beside the track at `x` from 1.7 to 6 m to the left.
    pub fn platform(&mut self, origin: DVec3, height: f64) {
        let mut p = Vec::new();
        level(&mut p, (1.7, 6.0), (-100.0, 100.0), height);
        wall(&mut p, (1.7, -100.0), (1.7, 100.0), (-1.0, height));
        self.chunk(2, origin, &p);
    }

    pub fn vehicle(&mut self, id: VehicleId, walk: Arc<VehicleWalk>, pose: Pose) {
        self.world.add_vehicle(id, walk, VehicleMotion::at(pose));
    }

    /// Two coaches one behind the other, coupled with their gangways, 0.7 m between them.
    pub fn train(&mut self, origin: DVec3, walk: &Arc<VehicleWalk>, count: u32) {
        for i in 0..count {
            let z = -f64::from(i) * 24.7;
            self.vehicle(
                VehicleId(i + 1),
                walk.clone(),
                at(origin.x, origin.y, origin.z + z, 0.0),
            );
            if i > 0 {
                assert!(
                    self.world
                        .couple((VehicleId(i), End::Rear), (VehicleId(i + 1), End::Front))
                );
            }
        }
    }

    /// Lets the first vehicle have a motion, and the others follow it as the coaches of a straight train do.
    pub fn roll(&mut self, velocity: DVec3, dt: f64) {
        let ids: Vec<VehicleId> = self.world.vehicles().map(|v| v.0).collect();
        for id in ids {
            let mut m = *self.world.vehicle(id).unwrap().motion();
            m.pose.position += velocity * dt;
            m.velocity = velocity;
            self.world.set_motion(id, m);
        }
    }

    pub fn put(&mut self, id: WalkerId, frame: Frame, position: DVec3, yaw: f64) {
        self.people
            .insert(id, Walker::new(frame, position, yaw, &Body::default()));
    }

    pub fn me(&self) -> &Walker {
        self.people.get(ME).unwrap()
    }

    pub fn step(&mut self, inputs: &BTreeMap<WalkerId, WalkInput>) {
        let e = self.people.step(inputs, DT, &self.world);
        self.events.extend(e);
        self.time += DT;
    }

    /// Everybody stands, but I hold these keys.
    pub fn hold(&mut self, input: WalkInput, seconds: f64) {
        self.hold_until(input, seconds, |_| false);
    }

    /// Returns whether it came to pass in the time.
    pub fn hold_until(&mut self, input: WalkInput, seconds: f64, done: impl Fn(&Walker) -> bool) -> bool {
        let steps = (seconds / DT).round() as usize;
        for _ in 0..steps {
            self.step(&BTreeMap::from([(ME, input)]));
            if done(self.me()) {
                return true;
            }
        }
        false
    }

    /// Walks towards places, one after the other, in the frame the person is in at the time. Fails when it takes too long.
    pub fn walk_to(&mut self, places: &[DVec2], run: bool) {
        for p in places {
            let mut left = 0;
            loop {
                let me = *self.me();
                let to = *p - DVec2::new(me.position.x, me.position.z);
                if to.length() < 0.12 {
                    break;
                }
                left += 1;
                assert!(left < 3000, "never got to {p} from {:?}", me);
                self.face(to);
                self.step(&BTreeMap::from([(ME, WalkInput { run, ..W })]));
            }
        }
    }

    pub fn face(&mut self, to: DVec2) {
        if let Some(w) = self.people.get_mut(ME) {
            w.yaw = to.x.atan2(to.y);
        }
    }

    pub fn count(&self, what: impl Fn(&WalkEvent) -> bool) -> usize {
        self.events.iter().filter(|e| what(&e.1)).count()
    }

    pub fn frames(&self) -> usize {
        self.count(|e| matches!(e, WalkEvent::Frame { .. }))
    }
}
