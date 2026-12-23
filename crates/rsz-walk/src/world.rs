// SPDX-License-Identifier: MPL-2.0
//! What people walk in: the ground, the vehicles as they stand now, their doors and coupled gangways.

use crate::geom::{Aabb, about, compose, flat, inverse, lift};
use crate::ground::{ChunkId, Ground, GroundChunk};
use crate::vehicle::{Ladder, OpeningKind, Seat, Side, VehicleWalk};
use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::{End, Frame, GRAVITY, Pose, VehicleId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Where a vehicle is and how it moves, in the world.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleMotion {
    /// In the world.
    pub pose: Pose,
    /// Of the origin of the vehicle, m/s.
    pub velocity: DVec3,
    /// rad/s, around the axis it points along.
    pub angular_velocity: DVec3,
    /// Of the origin of the vehicle, with what a curve adds, m/s^2. Better smoothed over some tenths of a second.
    pub acceleration: DVec3,
}

impl VehicleMotion {
    /// A vehicle standing still.
    pub fn at(pose: Pose) -> Self {
        Self {
            pose,
            velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            acceleration: DVec3::ZERO,
        }
    }

    /// The velocity of a point of the vehicle given in the world.
    pub fn velocity_at(&self, point: DVec3) -> DVec3 {
        self.velocity + self.angular_velocity.cross(point - self.pose.position)
    }

    /// Where the vehicle was, or will be, this many seconds away from now.
    pub fn pose_in(&self, seconds: f64) -> Pose {
        let turn = self.angular_velocity * seconds;
        let turned = turn
            .try_normalize()
            .map_or(DQuat::IDENTITY, |axis| about(axis, turn.length()));
        Pose {
            position: self.pose.position + self.velocity * seconds,
            rotation: (turned * self.pose.rotation).normalize(),
        }
    }

    fn is_finite(&self) -> bool {
        self.pose.position.is_finite()
            && self.pose.rotation.is_finite()
            && self.pose.rotation.is_normalized()
            && self.velocity.is_finite()
            && self.angular_velocity.is_finite()
            && self.acceleration.is_finite()
    }
}

/// A vehicle as people meet it.
#[derive(Clone, Debug)]
pub struct Vehicle {
    pub(crate) walk: Arc<VehicleWalk>,
    pub(crate) motion: VehicleMotion,
    openness: Vec<f64>,
    coupled: [Option<(VehicleId, End)>; 2],
}

impl Vehicle {
    /// What kind of vehicle it is.
    pub fn walk(&self) -> &Arc<VehicleWalk> {
        &self.walk
    }

    /// Where it is and how it moves.
    pub fn motion(&self) -> &VehicleMotion {
        &self.motion
    }

    /// The vehicle people can walk into at an end.
    pub fn coupled(&self, end: End) -> Option<(VehicleId, End)> {
        self.coupled[end.index()]
    }

    /// How far open an opening is, from 0 to 1.
    pub fn openness(&self, opening: usize) -> f64 {
        match self.walk.openings.get(opening).map(|o| o.kind) {
            Some(OpeningKind::Interior) => 1.0,
            Some(OpeningKind::Gangway(end)) => f64::from(self.coupled[end.index()].is_some()),
            Some(_) => self.openness.get(opening).copied().unwrap_or(0.0),
            None => 0.0,
        }
    }
}

/// A seat of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SeatRef {
    /// The vehicle it is in.
    pub vehicle: VehicleId,
    /// Its number among [`VehicleWalk::seats`].
    pub seat: u16,
}

/// A ladder of a vehicle, or of the scenery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LadderRef {
    /// What it stands in: a vehicle, or the world.
    pub frame: Frame,
    /// Its number among [`VehicleWalk::ladders`], or among those given to [`WalkWorld::set_ladders`].
    pub ladder: u16,
}

/// The floor between two coupled vehicles, in the frame it was asked for in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bridge {
    /// Two corners at the first vehicle, then the two of the second across from them.
    pub corners: [DVec3; 4],
    pub height: f64,
    /// The vehicle with the lower number comes first.
    pub vehicles: [VehicleId; 2],
}

impl Bridge {
    /// How far along the bridge a place is: 0 at the first vehicle, 1 at the second.
    pub fn along(&self, p: DVec3) -> f64 {
        let a = flat(self.corners[0] + self.corners[1]) * 0.5;
        let b = flat(self.corners[2] + self.corners[3]) * 0.5;
        let ab = b - a;
        (flat(p) - a).dot(ab) / ab.length_squared().max(1e-9)
    }
}

const CELL: f64 = 64.0;
/// How far the floor of a gangway reaches into each vehicle, so that no gap opens beside it in a curve.
const OVERLAP: f64 = 0.2;
/// Ends further apart than this aren't coupled, whatever is said.
const LONGEST_BRIDGE: f64 = 3.0;

/// All that people can touch. It holds no people.
#[derive(Clone, Debug, Default)]
pub struct WalkWorld {
    ground: Ground,
    ladders: Vec<Ladder>,
    vehicles: BTreeMap<VehicleId, Vehicle>,
    cells: BTreeMap<(i32, i32), Vec<VehicleId>>,
    /// Half the length of the longest vehicle.
    reach: f64,
}

fn cell_of(p: DVec3) -> (i32, i32) {
    (
        (p.x / CELL).floor().clamp(-1e9, 1e9) as i32,
        (p.z / CELL).floor().clamp(-1e9, 1e9) as i32,
    )
}

impl WalkWorld {
    /// Nothing at all.
    pub fn new() -> Self {
        Self::default()
    }

    /// The ground around the vehicles.
    pub fn ground(&self) -> &Ground {
        &self.ground
    }

    /// Adds a piece of the ground, in place of the one of the same name.
    pub fn add_chunk(&mut self, id: ChunkId, chunk: Arc<GroundChunk>) {
        self.ground.insert(id, chunk);
    }

    /// Takes a chunk away. `false` when there was none.
    pub fn remove_chunk(&mut self, id: ChunkId) -> bool {
        self.ground.remove(id)
    }

    /// The ladders of the scenery, in the world. Their numbers are what a [`LadderRef`] holds.
    pub fn set_ladders(&mut self, ladders: Vec<Ladder>) {
        self.ladders = ladders;
    }

    /// Adds a vehicle with its doors closed and its gangways free, in place of the one of the same number.
    pub fn add_vehicle(&mut self, id: VehicleId, walk: Arc<VehicleWalk>, motion: VehicleMotion) {
        self.remove_vehicle(id);
        let hull = walk.hull;
        if !hull.is_empty() {
            let far = hull.min.abs().max(hull.max.abs());
            self.reach = self.reach.max(flat(far).length().min(100.0));
        }
        let motion = if motion.is_finite() {
            motion
        } else {
            VehicleMotion::at(Pose::IDENTITY)
        };
        self.place(id, cell_of(motion.pose.position));
        self.vehicles.insert(
            id,
            Vehicle {
                openness: vec![0.0; walk.openings.len()],
                walk,
                motion,
                coupled: [None; 2],
            },
        );
    }

    fn place(&mut self, id: VehicleId, cell: (i32, i32)) {
        let list = self.cells.entry(cell).or_default();
        if let Err(at) = list.binary_search(&id) {
            list.insert(at, id);
        }
    }

    fn unplace(&mut self, id: VehicleId, cell: (i32, i32)) {
        if let Some(list) = self.cells.get_mut(&cell) {
            list.retain(|i| *i != id);
            if list.is_empty() {
                self.cells.remove(&cell);
            }
        }
    }

    /// Takes a vehicle away. Move the people in it out first: [`crate::People::leave_vehicle`].
    pub fn remove_vehicle(&mut self, id: VehicleId) -> bool {
        for end in End::BOTH {
            self.uncouple(id, end);
        }
        let Some(gone) = self.vehicles.remove(&id) else {
            return false;
        };
        self.unplace(id, cell_of(gone.motion.pose.position));
        true
    }

    /// A vehicle, when it is there.
    pub fn vehicle(&self, id: VehicleId) -> Option<&Vehicle> {
        self.vehicles.get(&id)
    }

    /// All of them, by their numbers.
    pub fn vehicles(&self) -> impl Iterator<Item = (VehicleId, &Vehicle)> {
        self.vehicles.iter().map(|(id, v)| (*id, v))
    }

    /// Tells where a vehicle is now. A motion which isn't numbers is refused, so that a fault of the physics leaves the
    /// people where they were. Returns whether it was taken.
    pub fn set_motion(&mut self, id: VehicleId, motion: VehicleMotion) -> bool {
        let Some(v) = self.vehicles.get_mut(&id).filter(|_| motion.is_finite()) else {
            return false;
        };
        let (from, to) = (cell_of(v.motion.pose.position), cell_of(motion.pose.position));
        v.motion = motion;
        if from != to {
            self.unplace(id, from);
            self.place(id, to);
        }
        true
    }

    /// Opens or closes one door, from 0 to 1.
    pub fn set_door(&mut self, id: VehicleId, opening: usize, openness: f64) {
        if let Some(o) = self
            .vehicles
            .get_mut(&id)
            .and_then(|v| v.openness.get_mut(opening))
        {
            *o = if openness.is_finite() {
                openness.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }

    /// Opens or closes all doors for passengers of a side, from 0 to 1.
    pub fn set_side_doors(&mut self, id: VehicleId, side: Side, openness: f64) {
        let Some(v) = self.vehicles.get(&id) else {
            return;
        };
        let doors: Vec<usize> = (0..v.walk.openings.len())
            .filter(|i| v.walk.openings[*i].kind == OpeningKind::Side(side))
            .collect();
        for d in doors {
            self.set_door(id, d, openness);
        }
    }

    /// Lets people walk between two vehicles. `false` when one of them has no gangway there.
    pub fn couple(&mut self, a: (VehicleId, End), b: (VehicleId, End)) -> bool {
        let fits = |(id, end): (VehicleId, End)| {
            self.vehicles
                .get(&id)
                .is_some_and(|v| v.walk.gangway(end).is_some())
        };
        if a.0 == b.0 || !fits(a) || !fits(b) {
            return false;
        }
        self.uncouple(a.0, a.1);
        self.uncouple(b.0, b.1);
        for (this, other) in [(a, b), (b, a)] {
            if let Some(v) = self.vehicles.get_mut(&this.0) {
                v.coupled[this.1.index()] = Some(other);
            }
        }
        true
    }

    /// Closes the way between two vehicles. Whoever stands on it falls, as in life.
    pub fn uncouple(&mut self, id: VehicleId, end: End) {
        let other = self
            .vehicles
            .get_mut(&id)
            .and_then(|v| v.coupled[end.index()].take());
        if let Some((other, other_end)) = other
            && let Some(v) = self.vehicles.get_mut(&other)
        {
            v.coupled[other_end.index()] = None;
        }
    }

    /// A seat, when its vehicle is there.
    pub fn seat(&self, seat: SeatRef) -> Option<&Seat> {
        self.vehicles
            .get(&seat.vehicle)?
            .walk
            .seats
            .get(usize::from(seat.seat))
    }

    /// A ladder, when what it stands in is there.
    pub fn ladder(&self, ladder: LadderRef) -> Option<&Ladder> {
        match ladder.frame {
            Frame::World => self.ladders.get(usize::from(ladder.ladder)),
            Frame::Vehicle(id) => self
                .vehicles
                .get(&id)?
                .walk
                .ladders
                .get(usize::from(ladder.ladder)),
        }
    }

    pub(crate) fn scenery_ladders(&self) -> &[Ladder] {
        &self.ladders
    }

    /// The pose of a frame in the world. `None` for a vehicle which isn't there.
    pub fn pose(&self, frame: Frame) -> Option<Pose> {
        match frame {
            Frame::World => Some(Pose::IDENTITY),
            Frame::Vehicle(id) => Some(self.vehicles.get(&id)?.motion.pose),
        }
    }

    /// The pose of one frame in another.
    pub fn relative(&self, of: Frame, within: Frame) -> Option<Pose> {
        if of == within {
            return Some(Pose::IDENTITY);
        }
        let of = self.pose(of)?;
        Some(match within {
            Frame::World => of,
            Frame::Vehicle(_) => compose(&inverse(&self.pose(within)?), &of),
        })
    }

    /// The velocity in the world of a point fixed in a frame, given in that frame.
    pub fn frame_velocity(&self, frame: Frame, point: DVec3) -> Option<DVec3> {
        match frame {
            Frame::World => Some(DVec3::ZERO),
            Frame::Vehicle(id) => {
                let m = &self.vehicles.get(&id)?.motion;
                Some(m.velocity_at(m.pose.to_parent(point)))
            }
        }
    }

    /// What somebody at rest in a frame feels pulling at them sideways, m/s^2, in that frame: braking pushes forwards, a curve
    /// outwards, less what the cant of the track takes away.
    pub fn pull(&self, frame: Frame, point: DVec3) -> DVec2 {
        let Frame::Vehicle(id) = frame else {
            return DVec2::ZERO;
        };
        let Some(v) = self.vehicles.get(&id) else {
            return DVec2::ZERO;
        };
        let m = &v.motion;
        let arm = m.pose.rotation * point;
        let turn = m.angular_velocity.cross(m.angular_velocity.cross(arm));
        flat(m.pose.rotation.inverse() * (-GRAVITY * DVec3::Y - m.acceleration - turn))
    }

    /// The vehicles whose body may touch a region of the world, in the order of their numbers.
    pub(crate) fn vehicles_near(&self, region: &Aabb, mut visit: impl FnMut(VehicleId, &Vehicle)) {
        if self.vehicles.is_empty() {
            return;
        }
        let (from, to) = (
            cell_of(region.min - DVec3::splat(self.reach)),
            cell_of(region.max + DVec3::splat(self.reach)),
        );
        let mut found: Vec<VehicleId> = Vec::new();
        for x in from.0..=to.0 {
            for (_, list) in self.cells.range((x, from.1)..=(x, to.1)) {
                found.extend(list);
            }
        }
        found.sort_unstable();
        for id in found {
            if let Some(v) = self.vehicles.get(&id) {
                let room = v.walk.hull.inflate(DVec3::splat(1.0)).to_parent(&v.motion.pose);
                if room.intersects(region) {
                    visit(id, v);
                }
            }
        }
    }

    /// The floor at an end of a vehicle to the one coupled there, seen from a frame.
    pub(crate) fn bridge(&self, id: VehicleId, end: End, within: Frame) -> Option<Bridge> {
        let other = self.vehicles.get(&id)?.coupled(end)?;
        let ((a, a_end), (b, b_end)) = if id < other.0 {
            ((id, end), other)
        } else {
            (other, (id, end))
        };
        let side = |v: VehicleId, end: End| {
            let pose = self.relative(Frame::Vehicle(v), within)?;
            let (_, o) = self.vehicles.get(&v)?.walk.gangway(end)?;
            let inside = o.center - lift(o.outward, 0.0) * OVERLAP;
            let half = lift(o.along(), 0.0) * (o.width * 0.5);
            Some((
                [pose.to_parent(inside - half), pose.to_parent(inside + half)],
                o.height,
            ))
        };
        let ((from, h1), (mut to, h2)) = (side(a, a_end)?, side(b, b_end)?);
        // the two ends look at each other, so the left of one is the right of the other
        let straight = from[0].distance_squared(to[0]) + from[1].distance_squared(to[1]);
        let crossed = from[0].distance_squared(to[1]) + from[1].distance_squared(to[0]);
        if crossed < straight {
            to.swap(0, 1);
        }
        let middle = |p: [DVec3; 2]| (p[0] + p[1]) * 0.5;
        (middle(from).distance(middle(to)) <= LONGEST_BRIDGE + 2.0 * OVERLAP).then_some(Bridge {
            corners: [from[0], from[1], to[0], to[1]],
            height: h1.max(h2),
            vehicles: [a, b],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_and_brakes_pull_people() {
        let mut w = WalkWorld::new();
        let id = VehicleId(1);
        let mut m = VehicleMotion::at(Pose::IDENTITY);
        w.add_vehicle(id, Arc::new(VehicleWalk::solid(20.0, 3.0, 0.5, 4.0)), m);
        m.velocity = DVec3::Z * 20.0;
        m.acceleration = DVec3::Z * -1.0;
        assert!(w.set_motion(id, m));
        let pull = w.pull(Frame::Vehicle(id), DVec3::ZERO);
        assert!(
            (pull - DVec2::new(0.0, 1.0)).length() < 1e-12,
            "braking throws forwards"
        );
        // a cant which matches the curve takes all of the pull away
        m.acceleration = DVec3::X * 0.8;
        m.pose.rotation = DQuat::from_rotation_z(-(0.8 / GRAVITY).atan());
        w.set_motion(id, m);
        assert!(w.pull(Frame::Vehicle(id), DVec3::ZERO).length() < 1e-9);
        m.velocity.x = f64::NAN;
        assert!(!w.set_motion(id, m));
        assert_eq!(w.pull(Frame::World, DVec3::ZERO), DVec2::ZERO);
    }

    #[test]
    fn vehicles_are_found_where_they_went() {
        let mut w = WalkWorld::new();
        let walk = Arc::new(VehicleWalk::solid(26.0, 3.0, 0.5, 4.0));
        for i in 0..50 {
            let at = Pose {
                position: DVec3::new(0.0, 0.0, f64::from(i) * 27.0),
                rotation: DQuat::IDENTITY,
            };
            w.add_vehicle(VehicleId(i), walk.clone(), VehicleMotion::at(at));
        }
        let near = |w: &WalkWorld, z: f64| {
            let c = DVec3::new(0.0, 1.0, z);
            let mut ids = Vec::new();
            w.vehicles_near(&Aabb::new(c - DVec3::ONE, c + DVec3::ONE), |id, _| ids.push(id.0));
            ids
        };
        assert_eq!(near(&w, 13.5 + 270.0), [10, 11]);
        let mut m = *w.vehicle(VehicleId(10)).unwrap().motion();
        m.pose.position.z = 5000.0;
        w.set_motion(VehicleId(10), m);
        assert_eq!(near(&w, 13.5 + 270.0), [11]);
        assert_eq!(near(&w, 5000.0), [10]);
        assert!(w.remove_vehicle(VehicleId(10)));
        assert!(near(&w, 5000.0).is_empty());
        assert!(
            !w.couple((VehicleId(1), End::Rear), (VehicleId(2), End::Front)),
            "no gangway"
        );
    }
}
