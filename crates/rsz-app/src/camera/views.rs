// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cameraviews.cpp, vehicle/cameraviews.h
//! The views of a train from outside which go with one of its vehicles: around a vehicle, from above for shunting, beside a
//! coupling, and from the trackside. Each is worked out from the place of the vehicle and the keys alone.
//!
//! The original can bend these around a planet; here the vertical is always `y`, as the whole of the world is a plane.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Radians a second of the left and right keys, and of the keys up and down.
const ORBIT_TURN: f64 = 1.2;
const ORBIT_CLIMB: f64 = 0.8;
/// The radius grows e times in a second of a key held.
const ORBIT_ZOOM: f64 = 1.0;
/// The same for the height of the view from above.
const TOPDOWN_ZOOM: f64 = 0.8;
/// Metres a second the view from above moves for each metre of its height.
const TOPDOWN_PAN: f64 = 0.6;
/// Metres a second of the view of a coupling.
const COUPLER_MOVE: f64 = 3.0;
/// The view of a coupling stands so far back from it, metres.
const COUPLER_STEP_BACK: f64 = 2.0;
/// The share of the gap to a vehicle coming closer which the view keeps from the side of the train.
const COUPLER_GAP_SHARE: f64 = 0.7;

/// The farthest an orbit goes, metres.
pub const ORBIT_MAX_RADIUS: f64 = 250.0;
/// The highest it goes, radians.
pub const ORBIT_MAX_ELEVATION: f64 = 1.4;
/// The lowest, if the rails let it.
pub const ORBIT_MIN_ELEVATION: f64 = -0.5;
/// The camera keeps this far above the rails, metres.
pub const RAIL_CLEARANCE: f64 = 0.5;
/// The highest view from above, metres.
pub const TOPDOWN_MAX_HEIGHT: f64 = 300.0;
/// The farthest it goes across the train, metres.
pub const TOPDOWN_MAX_ACROSS: f64 = 60.0;
/// Buffers are this high over the rails, metres.
pub const BUFFER_HEIGHT: f64 = 1.06;
/// The view of a coupling goes from this far from the side of a vehicle, metres.
pub const COUPLER_MIN_DISTANCE: f64 = 1.0;
/// To this far.
pub const COUPLER_MAX_DISTANCE: f64 = 40.0;
/// And this high over the buffers, metres.
pub const COUPLER_MIN_HEIGHT: f64 = -0.8;
/// At most.
pub const COUPLER_MAX_HEIGHT: f64 = 10.0;
/// A vehicle this near still counts as coming closer, metres.
pub const COUPLER_WATCH_RANGE: f64 = 150.0;
/// The eyes of who stands at the track, metres.
pub const TRACKSIDE_EYES: f64 = 1.7;
/// How far from the side of the train they stand, metres.
pub const TRACKSIDE_DISTANCE: f64 = 8.0;
/// The tail goes this far past before they move on, metres.
pub const TRACKSIDE_PASSED: f64 = 40.0;
/// The head may be this far away before they move on anyway, metres.
pub const TRACKSIDE_MAX_DISTANCE: f64 = 1000.0;
/// The train needs so long to reach a new spot, seconds.
pub const TRACKSIDE_LEAD_TIME: f64 = 15.0;
/// A new spot is at least so far ahead, metres.
pub const TRACKSIDE_MIN_LEAD: f64 = 80.0;
/// And at most so far.
pub const TRACKSIDE_MAX_LEAD: f64 = 500.0;

/// A vehicle as the views see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehiclePose {
    /// Its middle, at the height of the rails.
    pub position: DVec3,
    /// Towards its front.
    pub front: DVec3,
    /// Metres.
    pub length: f64,
    /// Metres.
    pub width: f64,
    /// Metres.
    pub height: f64,
}

/// Where the camera stands, what it looks at, and what is up in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    /// The camera.
    pub eye: DVec3,
    /// What it looks at.
    pub target: DVec3,
    /// Up in the picture.
    pub up: DVec3,
}

impl Sight {
    /// Whether a camera can be put there: the numbers are ones, and it doesn't look along its own up.
    pub fn is_usable(&self) -> bool {
        let look = self.target - self.eye;
        self.eye.is_finite()
            && self.target.is_finite()
            && self.up.is_finite()
            && look.length() >= 0.01
            && self.up.length() >= 0.5
            && look.normalize().dot(self.up.normalize()).abs() < 0.999
    }
}

/// The front of a vehicle laid flat. One which stands upright faces `-z`.
pub fn flat_front(front: DVec3) -> DVec3 {
    DVec3::new(front.x, 0.0, front.z)
        .try_normalize()
        .filter(|_| front.x.hypot(front.z) >= 1e-6)
        .unwrap_or(DVec3::NEG_Z)
}

/// To the left of a flat front.
pub fn flat_left(front: DVec3) -> DVec3 {
    DVec3::Y.cross(front)
}

fn flat_distance(a: DVec3, b: DVec3) -> f64 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// The place `step` further among `count`, held at the ends.
pub fn step_index(index: usize, count: usize, step: i32) -> usize {
    let last = i64::try_from(count.saturating_sub(1)).unwrap_or(i64::MAX);
    let index = i64::try_from(index).unwrap_or(i64::MAX);
    index.saturating_add(i64::from(step)).clamp(0, last) as usize
}

/// The vehicles at the head and at the tail of a train going in a direction. `None` without any.
pub fn train_ends(positions: &[DVec3], direction: DVec3) -> Option<(usize, usize)> {
    let way = flat_front(direction);
    let along = |index: &usize| positions[*index].dot(way);
    let all = || 0..positions.len();
    let head = all().max_by(|a, b| along(a).total_cmp(&along(b)))?;
    let tail = all().min_by(|a, b| along(a).total_cmp(&along(b)))?;
    Some((head, tail))
}

/// +1 when the front of a vehicle points the way the player drives, -1 when it points back. `cab` is the one of the driven
/// vehicle: 1 the front one, -1 the rear one, 0 none.
pub fn driving_facing(front: DVec3, driven_front: DVec3, cab: i32) -> f64 {
    let cab = if cab < 0 { -1.0 } else { 1.0 };
    let aligned = flat_front(front).dot(flat_front(driven_front));
    cab * if aligned < 0.0 { -1.0 } else { 1.0 }
}

/// Around the middle of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Orbit {
    /// Radians from the front of the vehicle towards its left.
    pub azimuth: f64,
    /// Radians above the horizon.
    pub elevation: f64,
    /// Metres; 0 stands for the usual one of the vehicle.
    pub radius: f64,
}

impl Orbit {
    /// Ahead of the vehicle on its left, a little above it.
    pub fn start(vehicle: &VehiclePose) -> Self {
        Self {
            azimuth: 0.6,
            elevation: 0.25,
            radius: Self::least_radius(vehicle).max(vehicle.length + 5.0),
        }
        .clamped(vehicle)
    }

    /// The point it goes around.
    pub fn centre(vehicle: &VehiclePose) -> DVec3 {
        vehicle.position + DVec3::Y * (0.4 * vehicle.height)
    }

    /// Outside of the body whichever way the camera looks.
    pub fn least_radius(vehicle: &VehiclePose) -> f64 {
        0.5 * vehicle.length.hypot(vehicle.width) + 1.0
    }

    /// The lowest elevation which keeps the camera above the rails.
    pub fn lowest(vehicle: &VehiclePose, radius: f64) -> f64 {
        let centre = 0.4 * vehicle.height;
        let sine = ((RAIL_CLEARANCE - centre) / radius.max(1e-3)).clamp(-1.0, 1.0);
        ORBIT_MIN_ELEVATION.max(math::asin(sine))
    }

    /// Held within its limits.
    pub fn clamped(mut self, vehicle: &VehiclePose) -> Self {
        let least = Self::least_radius(vehicle);
        if self.radius <= 0.0 {
            self.radius = least.max(vehicle.length + 5.0);
        }
        self.radius = self.radius.clamp(least, least.max(ORBIT_MAX_RADIUS));
        self.elevation = self
            .elevation
            .clamp(Self::lowest(vehicle, self.radius), ORBIT_MAX_ELEVATION);
        self.azimuth -= TAU * (self.azimuth / TAU).round();
        self
    }

    /// After some seconds of keys held (`x` to the right, `y` up, `z` back) and the mouse moved by `turn`: up and to the left.
    pub fn moved(self, keys: DVec3, turn: DVec2, seconds: f64, vehicle: &VehiclePose) -> Self {
        let mut orbit = self.clamped(vehicle);
        // the left key takes the camera clockwise as seen from above, as a step to the left would
        orbit.azimuth += keys.x * ORBIT_TURN * seconds + turn.y;
        orbit.elevation += keys.y * ORBIT_CLIMB * seconds - turn.x;
        orbit.radius *= math::exp(keys.z * ORBIT_ZOOM * seconds);
        orbit.clamped(vehicle)
    }

    /// Where the camera is.
    pub fn sight(&self, vehicle: &VehiclePose) -> Sight {
        let front = flat_front(vehicle.front);
        let around = front * math::cos(self.azimuth) + flat_left(front) * math::sin(self.azimuth);
        let way = around * math::cos(self.elevation) + DVec3::Y * math::sin(self.elevation);
        let target = Self::centre(vehicle);
        Sight {
            eye: target + way * self.radius,
            target,
            up: DVec3::Y,
        }
    }
}

/// Straight down on a train, for shunting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TopDown {
    /// Metres above the rails; 0 stands for the usual one.
    pub height: f64,
    /// Metres from the middle of the vehicle the way the player drives.
    pub along: f64,
    /// Metres to the right of the picture.
    pub across: f64,
}

impl TopDown {
    /// Over the roof.
    pub fn least_height(vehicle: &VehiclePose) -> f64 {
        vehicle.height + 3.0
    }

    /// Held within its limits: `limit` metres along the train either way.
    pub fn clamped(mut self, vehicle: &VehiclePose, limit: f64) -> Self {
        let lowest = Self::least_height(vehicle);
        if self.height <= 0.0 {
            self.height = 1.5 * vehicle.length;
        }
        self.height = self.height.clamp(lowest, lowest.max(TOPDOWN_MAX_HEIGHT));
        let limit = limit.max(0.0);
        self.along = self.along.clamp(-limit, limit);
        self.across = self.across.clamp(-TOPDOWN_MAX_ACROSS, TOPDOWN_MAX_ACROSS);
        self
    }

    /// After some seconds of keys held. The higher, the faster.
    pub fn moved(self, keys: DVec3, seconds: f64, vehicle: &VehiclePose, limit: f64) -> Self {
        let mut view = self.clamped(vehicle, limit);
        let pan = view.height * TOPDOWN_PAN * seconds;
        view.along -= keys.z * pan;
        view.across += keys.x * pan;
        view.height *= math::exp(keys.y * TOPDOWN_ZOOM * seconds);
        view.clamped(vehicle, limit)
    }

    /// Where the camera is; `facing` +1 puts the front of the vehicle up the picture.
    pub fn sight(&self, vehicle: &VehiclePose, facing: f64) -> Sight {
        let up = flat_front(vehicle.front) * if facing < 0.0 { -1.0 } else { 1.0 };
        let right = -flat_left(up);
        let ground = vehicle.position + up * self.along + right * self.across;
        Sight {
            eye: ground + DVec3::Y * self.height,
            target: ground,
            up,
        }
    }
}

/// An end of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coupler {
    /// At the height of the rails.
    pub position: DVec3,
    /// Out of its vehicle.
    pub outward: DVec3,
    /// Of its vehicle, metres.
    pub width: f64,
}

/// Beside a coupling, looking at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CouplerView {
    /// 1 on the left of the way outward, -1 on the right.
    pub side: f64,
    /// Metres above the buffers.
    pub height: f64,
    /// Metres from the side of the vehicle.
    pub distance: f64,
}

impl Default for CouplerView {
    fn default() -> Self {
        Self {
            side: 1.0,
            height: 0.4,
            distance: 2.5,
        }
    }
}

impl CouplerView {
    /// After some seconds of keys held.
    pub fn moved(mut self, keys: DVec3, seconds: f64) -> Self {
        if keys.x != 0.0 {
            self.side = -keys.x.signum();
        }
        let step = COUPLER_MOVE * seconds;
        self.distance = (self.distance + keys.z * step).clamp(COUPLER_MIN_DISTANCE, COUPLER_MAX_DISTANCE);
        self.height = (self.height + keys.y * step).clamp(COUPLER_MIN_HEIGHT, COUPLER_MAX_HEIGHT);
        self
    }

    /// Where the camera is. `other` is the coupler of a vehicle coming closer: the camera steps back to have both in sight.
    pub fn sight(&self, coupler: &Coupler, other: Option<DVec3>) -> Sight {
        let outward = flat_front(coupler.outward);
        let aside = flat_left(outward) * if self.side < 0.0 { -1.0 } else { 1.0 };
        let buffers = coupler.position + DVec3::Y * BUFFER_HEIGHT;
        let mut distance = self.distance;
        let target = match other {
            Some(other) => {
                distance = distance.max(COUPLER_GAP_SHARE * flat_distance(coupler.position, other));
                (buffers + other + DVec3::Y * BUFFER_HEIGHT) * 0.5
            }
            None => buffers + outward,
        };
        distance = distance.min(COUPLER_MAX_DISTANCE);
        Sight {
            eye: buffers - outward * COUPLER_STEP_BACK
                + aside * (0.5 * coupler.width + distance)
                + DVec3::Y * self.height,
            target,
            up: DVec3::Y,
        }
    }
}

/// The coupling of a train of `count` vehicles the view begins at, from 0 at its front to `count` at its rear: the end another
/// vehicle comes closer to, else the front. The gaps are to such vehicles.
pub fn first_coupling(front: Option<f64>, rear: Option<f64>, count: usize) -> usize {
    let watched = |gap: Option<f64>| gap.filter(|gap| (0.0..=COUPLER_WATCH_RANGE).contains(gap));
    match (watched(front), watched(rear)) {
        (None, Some(_)) => count,
        (Some(front), Some(rear)) if rear < front => count,
        _ => 0,
    }
}

/// A point on a line which bends by `curvature` (1/m, positive to the left), and the way it goes there.
pub fn along_arc(start: DVec3, direction: DVec3, curvature: f64, distance: f64) -> (DVec3, DVec3) {
    let way = flat_front(direction);
    if curvature.abs() < 1e-6 {
        return (start + way * distance, way);
    }
    let left = flat_left(way);
    let angle = curvature * distance;
    let (sin, cos) = (math::sin(angle), math::cos(angle));
    (
        start + way * (sin / curvature) + left * ((1.0 - cos) / curvature),
        way * cos + left * sin,
    )
}

/// How the line bends under two vehicles of a train, `a` ahead of `b`; 0 when they stand too close to tell.
pub fn line_curvature(a: (DVec3, DVec3), b: (DVec3, DVec3)) -> f64 {
    let distance = flat_distance(a.0, b.0);
    if distance < 1.0 {
        return 0.0;
    }
    let (ahead, behind) = (flat_front(a.1), flat_front(b.1));
    math::atan2(behind.cross(ahead).y, behind.dot(ahead)) / distance
}

/// A train as who stands at the track sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainMotion {
    /// The end it goes with ahead, at the height of the rails.
    pub head: DVec3,
    /// The other end.
    pub tail: DVec3,
    /// The way it goes.
    pub direction: DVec3,
    /// m/s.
    pub speed: f64,
    /// Of the line at the head, 1/m, positive to the left.
    pub curvature: f64,
    /// Of the vehicles, metres.
    pub width: f64,
}

/// Somebody who stands beside the line, watches the train go by, and walks to a new spot ahead of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trackside {
    /// Their eyes.
    pub spot: DVec3,
    /// 1 on the left of the line, -1 on the right.
    pub side: f64,
    /// They have a spot.
    pub placed: bool,
}

impl Default for Trackside {
    fn default() -> Self {
        Self {
            spot: DVec3::ZERO,
            side: -1.0,
            placed: false,
        }
    }
}

impl Trackside {
    /// Whether the train has gone by, or far away.
    pub fn is_over(&self, train: &TrainMotion) -> bool {
        if !self.placed {
            return true;
        }
        let way = flat_front(train.direction);
        (self.spot - train.tail).dot(way) < -TRACKSIDE_PASSED
            || flat_distance(self.spot, train.head) > TRACKSIDE_MAX_DISTANCE
    }

    /// The next spot ahead of the train, on the other side.
    pub fn next(&self, train: &TrainMotion) -> Self {
        let mut lead = (train.speed * TRACKSIDE_LEAD_TIME).clamp(TRACKSIDE_MIN_LEAD, TRACKSIDE_MAX_LEAD);
        if train.curvature.abs() * lead > FRAC_PI_2 {
            // the line comes round: no further than a quarter of the circle
            lead = 0.5 * PI / train.curvature.abs();
        }
        let (point, heading) = along_arc(train.head, train.direction, train.curvature, lead);
        let side = if self.placed { -self.side } else { self.side };
        Self {
            spot: point
                + flat_left(heading) * (side * (0.5 * train.width + TRACKSIDE_DISTANCE))
                + DVec3::Y * TRACKSIDE_EYES,
            side,
            placed: true,
        }
    }

    /// Where the camera is.
    pub fn sight(&self, target: DVec3) -> Sight {
        Sight {
            eye: self.spot,
            target,
            up: DVec3::Y,
        }
    }
}

/// 50 m ahead of a vehicle and 10 m aside, for one which drives by. `ahead` and `left` are those of the occupied cab.
pub fn drive_by(position: DVec3, ahead: DVec3, left: DVec3) -> DVec3 {
    position + ahead * 50.0 + DVec3::new(-10.0 * left.x, 1.6, -10.0 * left.z)
}

/// Right outside of a vehicle, beside where the camera was.
pub fn beside(camera: DVec3, position: DVec3, left: DVec3, width: f64) -> DVec3 {
    DVec3::new(camera.x, position.y, camera.z) + left * width + DVec3::new(1.25 * left.x, 1.6, 1.25 * left.z)
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;
