// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h, vehicle/derailmotion.cpp (derail_motion::body)
//! The motion of a vehicle on the ground beside the track, from leaving the rails until the friction stops it.
//!
//! - Along: the longitudinal motion stays with the physics of the vehicle, which brakes it with [`OffTrackState::friction`],
//!   takes [`OffTrackState::grade`] under it and passes the forces of the couplings on; each step gives the distance travelled
//!   along the heading.
//! - The heading, the way it travels: that of the vehicle when it derailed, turned out of the curve by the sideways speed it left
//!   the rail with. From then on the friction of a body sliding askew and the sideways part of the forces of its couplings turn
//!   it, little at speed.
//! - The yaw: the body turns about its vertical axis by itself, apart from the way it travels: the forces of the couplings at its
//!   ends turn it, the friction of the ground under the length of it holds it.
//! - Sideways: it slides across its heading only where the ground slopes more than the friction holds, down an embankment say.
//! - The height and the attitude: the ground under its supports gives its height, its pitch and its roll; it doesn't sink into the
//!   ground, it falls off a step.
//! - Tipping over: about the wheels of one side, as a rigid body with the lean of its suspension. Once over its tipping angle it
//!   falls on its side, at 90 degrees, and stays there.
//!
//! The steps are cut to 0.01 s inside, so the result doesn't depend on the step of the simulation.

use std::f64::consts::FRAC_PI_2;

use glam::DVec3;
use rsz_core::{ByEnd, End, GRAVITY, math};
use rsz_dynamics::derailment::OVERTURNED_FRICTION;

use super::contact::EndForce;
use super::departure::{
    GUIDED_FRICTION, LATERAL_FRICTION, SOIL_TRIP_FRICTION, TYRE_FRICTION, departure_angle,
    sliding_friction,
};
use super::state::{BodyPose, BodyShape, EndLoad, LeavingCause, OffTrackState, Scatter};
use super::vector::{angle_between, clamp, left_of, lerp, level, max, min, sign_of, turned};
use super::{Ground, Start};

/// The longest step of the motion \[s\] (`substep`).
pub const SUBSTEP: f64 = 0.01;
/// A step longer than this many of them is cut into longer ones: nobody waits for the motion of an hour.
const MOST_SUBSTEPS: f64 = 10_000.0;
/// The slowest a point of the body slides at \[m/s\]: the friction under one going slower holds it as much as it goes
/// (`creep_speed`).
pub const CREEP_SPEED: f64 = 0.05;
/// The fastest the body turns about its vertical axis \[rad/s\] (`most_yaw_rate`).
pub const MOST_YAW_RATE: f64 = 2.0;
/// The slowest the heading is turned at by the forces across it \[m/s\]: slower, the vehicle stops where it goes
/// (`turning_speed`).
pub const TURNING_SPEED: f64 = 0.5;
/// The points the friction under a body on its side is taken at, along it (`friction_points`).
const FRICTION_POINTS: i32 = 8;
/// How long the curve can keep tipping over a vehicle on its outer wheels \[s\] (`guidance_time`).
pub const GUIDANCE_TIME: f64 = 5.0;
/// How high a step up the vehicle can climb onto, for the ground under it \[m\] (`step_up`).
pub const STEP_UP: f64 = 1.0;
/// A vehicle on its side \[rad\] (`half_turn`).
pub const ON_ITS_SIDE: f64 = FRAC_PI_2;

/// The ground under the supports of the vehicle (`footing`).
struct Footing {
    /// Under the middle, not under any support \[m\].
    level: f64,
    /// The rise per metre forwards.
    grade: f64,
    /// The rise per metre to the left.
    cross: f64,
}

/// The friction under the body, per its mass (`drag`).
#[derive(Default)]
struct Drag {
    /// \[m/s2\].
    force: DVec3,
    /// About its middle \[m2/s2\].
    moment: f64,
    /// The sideways load which trips it over \[m/s2\].
    trip: f64,
}

/// The side of the body as a number.
fn side(value: i32) -> f64 {
    f64::from(value)
}

impl OffTrackState {
    /// The vehicle leaves the rails, set apart from the others by the scatter (`begin`).
    pub fn begin(&mut self, start: &Start, shape: &BodyShape, ground: &dyn Ground, scatter: &Scatter) {
        let centre = max(shape.centre_of_gravity, 0.3);
        let pivot = 0.5 * max(shape.contact_spacing, 0.5);
        let lever = centre + shape.flexibility * max(0.0, centre - shape.roll_centre);
        let reach = math::hypot(pivot, lever);
        let front = level(start.front, DVec3::Z);
        // out of the curve, the way it travels
        let direction = if start.speed < 0.0 { -1.0 } else { 1.0 };
        let mut turn = side(start.outward)
            * direction
            * departure_angle(start.reason, start.speed, start.acceleration);
        if !start.reason.goes_straight_on() {
            turn += scatter.departure;
        }
        let heading = level(turned(front, DVec3::Y, turn), front);
        *self = Self {
            active: true,
            reason: start.reason,
            shape: shape.clone(),
            scatter: scatter.clone(),
            // the body a box turning about its middle
            yaw_gyration: max(
                (shape.length * shape.length + shape.width * shape.width) / 12.0,
                1.0,
            ),
            pivot,
            lever,
            tip_angle: math::atan2(pivot, lever),
            reach,
            // the body a box rolling about its middle, carried over to the wheels it tips about
            gyration: reach * reach + (shape.width * shape.width + shape.height * shape.height) / 12.0,
            position: start.position,
            origin: start.position,
            heading,
            line: level(start.line, front),
            speed: start.speed,
            axis: level(turned(heading, DVec3::Y, scatter.yaw), heading),
            ..Self::default()
        };
        if start.reason == LeavingCause::Overturned {
            self.guided = true;
            self.outward = if start.outward == 0 { 1 } else { start.outward };
            self.guide_acceleration = start.acceleration.abs();
            self.guide_speed = max(start.speed.abs(), 0.1);
        } else {
            self.yaw_rate = scatter.yaw_rate;
        }
        let foot = self.find_footing(ground);
        self.pitch = foot.grade;
        self.grade = foot.grade;
        self.cross = foot.cross;
        self.place();
    }

    /// Where the forces of the couplings act on the body, which turns under them through the next step. The original gives them
    /// to [`Self::step`] itself; without a call before it the last ones go on. A force which is no number is none.
    pub fn load_ends(&mut self, ends: &ByEnd<EndForce>) {
        let left = self.left();
        for end in End::BOTH {
            let given = &ends[end];
            if !(given.force.is_finite() && given.point.is_finite()) {
                self.ends[end] = EndLoad::default();
                continue;
            }
            let arm = DVec3::new(
                given.point.x - self.position.x,
                0.0,
                given.point.z - self.position.z,
            );
            self.ends[end] = EndLoad {
                force: DVec3::new(given.force.x, 0.0, given.force.z),
                along: arm.dot(self.axis),
                across: arm.dot(left),
            };
        }
    }

    /// The step of a time \[s\], in which the vehicle travelled a distance \[m\] along its heading (forwards along its front) and has a
    /// speed \[m/s\] along it at its end; the couplings of its ends push or pull it through the step with [`Self::load_ends`]
    /// (`step`).
    pub fn step(&mut self, dt: f64, distance: f64, speed: f64, ground: &dyn Ground) {
        if !self.active || dt <= 0.0 || ![dt, distance, speed].into_iter().all(f64::is_finite) {
            return;
        }
        let steps = clamp((dt / SUBSTEP - 1e-9).ceil(), 1.0, MOST_SUBSTEPS);
        let length = dt / steps;
        let start_speed = self.speed;
        // the heading turned about within the step goes the other way along with the rest of the step
        let mut direction = 1.0;
        for index in 1..=steps as u32 {
            let speed = lerp(start_speed, direction * speed, f64::from(index) / steps);
            let reversals = self.reversals;
            self.advance(length, direction * distance / steps, speed, ground);
            if self.reversals != reversals {
                direction = -direction;
            }
        }
        self.speed = direction * speed;
        self.place();
    }

    fn advance(&mut self, dt: f64, distance: f64, speed: f64, ground: &dyn Ground) {
        self.position += self.heading * distance + self.left() * (self.lateral * dt);
        let travelled = math::hypot(distance, self.lateral * dt);
        self.travelled += travelled;
        self.time += dt;
        let foot = self.find_footing(ground);
        self.pitch = foot.grade;
        // along the way it goes: of the slope along the body and across it
        self.grade =
            foot.grade * self.heading.dot(self.axis) + foot.cross * self.heading.dot(self.left());
        self.cross = foot.cross;
        self.firm = ground.is_firm(self.position.x, self.position.z);
        self.fall(dt, foot.level, travelled);
        self.slide(dt, foot.cross);
        self.tip(dt, foot.cross, speed);
        self.turn(dt, speed);
        if self.guided {
            self.guide_time += dt;
            if self.tipping >= self.tip_angle || speed.abs() < 0.5 || self.guide_time > GUIDANCE_TIME {
                self.guided = false;
            }
        }
    }

    fn find_footing(&self, ground: &dyn Ground) -> Footing {
        /// A step up under the middle, and as much more under a support away from it as such a slope rises: what is higher is
        /// over the vehicle, not under it (a bridge, a roof).
        const STEEPEST: f64 = 2.0;
        let left = self.left();
        let sample = |point: DVec3| {
            let reach = math::hypot(point.x - self.position.x, point.z - self.position.z);
            ground
                .height(
                    point.x,
                    point.z,
                    self.position.y + STEP_UP + STEEPEST * reach,
                )
                .filter(|height| height.is_finite())
                .unwrap_or(self.position.y)
        };
        let base = max(self.shape.base, 1.0);
        let ahead = self.axis * (0.5 * base);
        // upright it stands on its wheels; tipping over, it comes to rest on the side of its body, which reaches out from the
        // wheels it tips about as far as the body is high
        let lean = math::sin(self.tipping);
        let middle = left * (side(self.side) * lean * 0.5 * self.shape.height);
        let span = self.pivot + lean * max(0.0, 0.5 * self.shape.height - self.pivot);
        let aside = left * span;
        let front_left = sample(self.position + middle + ahead + aside);
        let front_right = sample(self.position + middle + ahead - aside);
        let rear_left = sample(self.position + middle - ahead + aside);
        let rear_right = sample(self.position + middle - ahead - aside);
        Footing {
            level: max(
                0.25 * (front_left + front_right + rear_left + rear_right),
                sample(self.position),
            ),
            // a step under one support is no slope steeper than 2 in 1
            grade: clamp(
                (front_left + front_right - rear_left - rear_right) / (2.0 * base),
                -STEEPEST,
                STEEPEST,
            ),
            cross: clamp(
                (front_left + rear_left - front_right - rear_right) / (4.0 * span),
                -STEEPEST,
                STEEPEST,
            ),
        }
    }

    /// Down to the ground at a level, or onto it, having travelled so far over the ground in the step.
    fn fall(&mut self, dt: f64, level: f64, travel: f64) {
        /// On the ground it follows it down a slope as steep as 1:1.5; off a steeper drop it falls.
        const FOLLOWS: f64 = 1.0 / 1.5;
        if self.grounded && self.position.y - level <= max(0.02, FOLLOWS * travel) {
            self.position.y = level;
            return;
        }
        self.fall_speed -= GRAVITY * dt;
        let height = self.position.y + self.fall_speed * dt;
        self.grounded = height <= level;
        if self.grounded {
            self.position.y = level;
            self.fall_speed = 0.0;
        } else {
            self.position.y = height;
        }
    }

    fn slide(&mut self, dt: f64, cross: f64) {
        if !self.grounded {
            // in the air nothing holds it, nor pushes it
            return;
        }
        let angle = math::atan(cross);
        // down the slope, to the left positive; held by the friction of its weight on the slope
        self.lateral -= GRAVITY * math::sin(angle) * dt;
        let held = self.sideways_friction() * GRAVITY * math::cos(angle) * dt;
        if self.lateral.abs() <= held {
            self.lateral = 0.0;
        } else {
            self.lateral -= sign_of(self.lateral) * held;
        }
    }

    /// The lateral acceleration on the centre of gravity \[m/s2\], to the left positive, in the plane of the ground.
    fn lateral_load(&self, cross: f64, speed: f64) -> f64 {
        let angle = math::atan(cross);
        let mut load = 0.0;
        if self.grounded {
            load = if self.lateral == 0.0 {
                // standing on the slope, the weight pulls it down the slope, the friction holds its feet
                -GRAVITY * math::sin(angle)
            } else {
                // sliding across, the friction under its wheels or its side trips it the way it slides
                sign_of(self.lateral) * self.sideways_friction() * GRAVITY * math::cos(angle)
            };
            // going askew, the friction across it trips it too
            load += self.trip;
        }
        if self.guided {
            let share = speed / self.guide_speed;
            load += side(self.outward) * self.guide_acceleration * share * share;
        }
        load
    }

    fn tip(&mut self, dt: f64, cross: f64, speed: f64) {
        // a wreck of a road collision tips over the same way: on the road its tyres slide under what lifts the wheels of a car,
        // past it the soil trips it
        if self.is_lying() {
            return;
        }
        let normal = GRAVITY * math::cos(math::atan(cross));
        let load = self.lateral_load(cross, speed);
        if self.side == 0 {
            // upright: it starts to tip once the load lifts the wheels of the other side
            if load.abs() * math::cos(self.tip_angle) - normal * math::sin(self.tip_angle) <= 0.0 {
                return;
            }
            self.side = if load > 0.0 { 1 } else { -1 };
        }
        let angle = self.tipping - self.tip_angle;
        let acceleration = self.reach / self.gyration
            * (side(self.side) * load * math::cos(angle) + normal * math::sin(angle));
        self.tip_rate += acceleration * dt;
        self.tipping += self.tip_rate * dt;
        if self.tipping <= 0.0 {
            // back on its wheels
            self.tipping = 0.0;
            self.tip_rate = 0.0;
            self.side = 0;
        } else if self.tipping >= ON_ITS_SIDE {
            // on its side, where it stays
            self.tipping = ON_ITS_SIDE;
            self.tip_rate = 0.0;
        }
    }

    /// To the left of the body (`left_of_heading`).
    fn left(&self) -> DVec3 {
        left_of(self.axis)
    }

    /// How far it is over, from 0 upright to 1 on its side.
    fn tipped_share(&self) -> f64 {
        clamp(self.tipping / ON_ITS_SIDE, 0.0, 1.0)
    }

    fn friction_along(&self) -> f64 {
        if self.reason == LeavingCause::Road {
            // on its tyres, rising to the friction of a body on its side as it tips over
            return lerp(TYRE_FRICTION, OVERTURNED_FRICTION, self.tipped_share());
        }
        sliding_friction(self.tipping, self.guided)
    }

    fn friction_across(&self) -> f64 {
        if self.reason == LeavingCause::Road {
            // across its tyres on the road, across its rims furrowing soft ground, and on its side the friction of the body
            let wheels = if self.firm {
                TYRE_FRICTION
            } else {
                SOIL_TRIP_FRICTION
            };
            return lerp(wheels, OVERTURNED_FRICTION, self.tipped_share());
        }
        if self.guided {
            GUIDED_FRICTION
        } else {
            max(LATERAL_FRICTION, self.friction_along())
        }
    }

    /// Of the vehicle sliding sideways down a slope: of its wheels or its side, of the tyres or the rims of a road wreck.
    fn sideways_friction(&self) -> f64 {
        if self.reason == LeavingCause::Road {
            self.friction_across()
        } else {
            LATERAL_FRICTION
        }
    }

    /// The friction under the front or the rear half of the body, of the friction of the motion.
    fn friction_share(&self, front: bool) -> f64 {
        if front {
            self.scatter.friction_front
        } else {
            self.scatter.friction_rear
        }
    }

    /// The leading end biting into the ballast now: 1 its front, -1 its rear, none.
    fn biting(&self) -> Option<f64> {
        let scatter = &self.scatter;
        if scatter.dig_in < 0.0
            || self.guided
            || !self.grounded
            || self.time < scatter.dig_in
            || self.time >= scatter.dig_in + scatter.dig_in_time
        {
            return None;
        }
        // the end it goes towards
        let going = if self.speed < 0.0 {
            -self.heading
        } else {
            self.heading
        };
        Some(if going.dot(self.axis) >= 0.0 { 1.0 } else { -1.0 })
    }

    /// The friction along the heading now, of its weight: of the body sliding along itself, more the more askew it goes, up to
    /// the friction across it going sideways (`friction`).
    pub fn friction(&self) -> f64 {
        let along = self.heading.dot(self.axis);
        let across = 1.0 - along * along;
        let mut result = 0.5
            * (self.friction_share(true) + self.friction_share(false))
            * (self.friction_along() * along * along + self.friction_across() * across);
        if self.biting().is_some() {
            // under half of its weight
            result += 0.5 * (self.scatter.dig_in_friction - 1.0) * self.friction_along();
        }
        result
    }

    /// The velocity of the middle \[m/s\], level (`velocity`).
    pub fn velocity(&self) -> DVec3 {
        self.heading * self.speed + self.left() * self.lateral
    }

    /// Hit by another body: the velocity and the yaw rate change by these, the heading becomes the way it goes then, turned about
    /// where it goes rear first. [`Self::speed`] after it is the one its vehicle goes on with (`kick`).
    pub fn kick(&mut self, velocity: DVec3, yaw_rate: f64) {
        if !self.active {
            return;
        }
        let moving = self.heading * self.speed + DVec3::new(velocity.x, 0.0, velocity.z);
        let speed = moving.length();
        if speed > 1e-6 {
            self.heading = moving / speed;
            self.speed = speed;
            if self.heading.dot(self.axis) < 0.0 {
                self.turn_about();
            }
        } else {
            self.speed = 0.0;
        }
        self.yaw_rate = clamp(self.yaw_rate + yaw_rate, -MOST_YAW_RATE, MOST_YAW_RATE);
    }

    /// It goes rear first: the heading stays within a right angle of the front of the body, so the speed along it goes with the
    /// body, and changes its sign.
    fn turn_about(&mut self) {
        self.heading = -self.heading;
        self.speed = -self.speed;
        self.reversals = self.reversals.wrapping_add(1);
    }

    /// Moved over by an offset, level, out of another body it is in (`nudge`).
    pub fn nudge(&mut self, offset: DVec3) {
        if !self.active {
            return;
        }
        self.position += DVec3::new(offset.x, 0.0, offset.z);
        self.place();
    }

    /// The ends of the vehicle crushed by so much \[m\], for the room its body takes (`crushed`).
    pub fn set_crushed(&mut self, front: f64, rear: f64) {
        self.pose.crushed_front = max(front, 0.0);
        self.pose.crushed_rear = max(rear, 0.0);
    }

    /// The angle \[rad\] its body is turned by off the line of the track where it left the rails, to the left positive (`yaw`).
    pub fn yaw(&self) -> f64 {
        angle_between(self.line, self.axis)
    }

    /// How far the body tipped over from its wheels \[rad\], to the left positive; 90 degrees: it lies on its side (`tipping`).
    pub fn tipped(&self) -> f64 {
        side(self.side) * self.tipping
    }

    /// The roll of the body against the level \[rad\], to the left positive: the tipping and the slope across it (`roll`).
    pub fn roll(&self) -> f64 {
        // the ground rising to the left leans it to the right
        self.tipped() - math::atan(self.cross)
    }

    /// It lies on its side (`lying`).
    pub fn is_lying(&self) -> bool {
        self.tipping >= ON_ITS_SIDE - 1e-9
    }

    /// How far it is from the place it left the rails at along the line of the track there \[m\] (`along`).
    pub fn along(&self) -> f64 {
        (self.position - self.origin).dot(self.line)
    }

    /// How far it is across that line, to the left positive \[m\] (`across`).
    pub fn across(&self) -> f64 {
        (self.position - self.origin).dot(left_of(self.line))
    }

    /// At rest: not sliding, not tipping, on the ground (`at_rest`).
    pub fn is_at_rest(&self) -> bool {
        self.active
            && self.grounded
            && self.speed.abs() < 0.01
            && self.lateral == 0.0
            && self.tip_rate == 0.0
            && self.yaw_rate == 0.0
            && !self.guided
    }

    /// The friction under the body going along its heading at a speed and turning at a yaw rate.
    fn friction_under(&self, speed: f64, yaw_rate: f64) -> Drag {
        let mut result = Drag::default();
        if !self.grounded {
            // nothing holds it in the air
            return result;
        }
        let left = self.left();
        let axis = self.axis;
        let along = self.friction_along();
        let across = self.friction_across();
        // upright it stands on its bogies (the ends of its base), on its side it lies along all of its length
        let share = self.tipped_share();
        let base = max(self.shape.base, 1.0);
        let span = max(self.shape.length, base);
        let velocity = self.heading * speed;
        let mut point = |at_along: f64, at_across: f64, weight: f64| {
            // the friction under a point of the body: against the way it slides there, along the body and across it as each
            // holds; slower than the creep, as much as it slides
            let motion = velocity + left * (yaw_rate * at_along) - axis * (yaw_rate * at_across);
            let speed = max(motion.length(), CREEP_SPEED);
            let force = -(GRAVITY * weight)
                * (along * motion.dot(axis) * axis + across * motion.dot(left) * left)
                / speed;
            result.force += force;
            // about the vertical, to the left positive
            result.moment += at_along * force.dot(left) - at_across * force.dot(axis);
        };
        if share < 1.0 {
            for end in [1.0, -1.0] {
                point(
                    end * 0.5 * base,
                    0.0,
                    (1.0 - share) * 0.5 * self.friction_share(end > 0.0),
                );
            }
        }
        if share > 0.0 {
            let points = f64::from(FRICTION_POINTS);
            for index in 0..FRICTION_POINTS {
                let along_body = span * ((f64::from(index) + 0.5) / points - 0.5);
                point(
                    along_body,
                    0.0,
                    share * self.friction_share(along_body > 0.0) / points,
                );
            }
        }
        if let Some(end) = self.biting() {
            // the leading end bites into the ballast at one of its wheels, under half of its weight; on its side, at a corner of
            // its body
            point(
                end * 0.5 * lerp(base, 0.5 * span, share),
                side(self.scatter.dig_in_side) * lerp(self.pivot, 0.5 * self.shape.height, share),
                0.5 * (self.scatter.dig_in_friction - 1.0),
            );
        }
        // the way it slides across, the friction trips it
        result.trip = -result.force.dot(left);
        result
    }

    /// The body turns, and the way it travels turns, through the substep.
    fn turn(&mut self, dt: f64, speed: f64) {
        // the forces of the couplings, per the mass
        let left = self.left();
        let mut moment = 0.0;
        let mut push = DVec3::ZERO;
        if self.shape.mass > 0.0 {
            for end in End::BOTH {
                let load = &self.ends[end];
                let arm = self.axis * load.along + left * load.across;
                moment += (arm.z * load.force.x - arm.x * load.force.z) / self.shape.mass;
                push += load.force / self.shape.mass;
            }
        }
        if self.guided {
            // on its outer wheels on the rail it goes along the rail
            self.yaw_rate = 0.0;
            self.trip = 0.0;
            return;
        }
        // the body: the couplings turn it, and the friction under it where it differs between the ends of a body going askew;
        // the friction holds it against turning, never turning it back the other way
        let driving = self.friction_under(speed, 0.0).moment;
        let mut rate = self.yaw_rate + (moment + driving) / self.yaw_gyration * dt;
        let change = (self.friction_under(speed, rate).moment - driving) / self.yaw_gyration * dt;
        rate = if (rate + change) * rate <= 0.0 {
            0.0
        } else {
            rate + change
        };
        if speed.abs() < CREEP_SPEED && self.lateral == 0.0 && rate.abs() < 0.01 && self.grounded {
            // at a standstill it doesn't turn as long as the friction under it holds against the couplings: on its bogies at
            // half the base from the middle, lying along the length a quarter of it on average
            let arm = lerp(
                0.5 * max(self.shape.base, 1.0),
                0.25 * max(self.shape.length, self.shape.base),
                self.tipped_share(),
            );
            if moment.abs() <= GRAVITY * self.friction_across() * arm {
                rate = 0.0;
            }
        }
        self.yaw_rate = clamp(rate, -MOST_YAW_RATE, MOST_YAW_RATE);
        self.axis = level(turned(self.axis, DVec3::Y, self.yaw_rate * dt), self.axis);

        // the way it travels: the friction of the body going askew turns it towards the body (no further), the couplings pushing
        // across it turn it their way; the faster it goes, the less
        let drag = self.friction_under(speed, self.yaw_rate);
        self.trip = drag.trip;
        if self.grounded && speed.abs() >= TURNING_SPEED {
            let across = left_of(self.heading);
            let towards = if self.heading.dot(self.axis) >= 0.0 {
                self.axis
            } else {
                -self.axis
            };
            let off = angle_between(self.heading, towards);
            let by_friction = drag.force.dot(across) * dt / speed;
            let by_friction = if by_friction * off <= 0.0 {
                0.0
            } else {
                sign_of(off) * min(by_friction.abs(), off.abs())
            };
            let by_push = push.dot(across) * dt / speed;
            let turning = clamp(by_friction + by_push, -MOST_YAW_RATE * dt, MOST_YAW_RATE * dt);
            self.heading = level(turned(self.heading, DVec3::Y, turning), self.heading);
        }
        if self.heading.dot(self.axis) < 0.0 {
            // the body turned past a right angle off the way it goes
            self.turn_about();
        }
    }

    /// Where the body is by its motion (`place`).
    fn place(&mut self) {
        // the plane of the ground under the supports
        let front = (self.axis + DVec3::Y * self.pitch).normalize();
        let flat_left = (self.left() + DVec3::Y * self.cross).normalize();
        let up = front.cross(flat_left).normalize();
        let left = up.cross(front);
        // tipped about the wheels of its side: turned about the front, the up going over to that side
        let angle = -side(self.side) * self.tipping;
        let pivot = self.position + left * (side(self.side) * self.pivot);
        let mut origin = pivot + turned(self.position - pivot, front, angle);
        let tipped_left = turned(left, front, angle);
        let tipped_up = turned(up, front, angle);
        // the body doesn't go into the ground: the lowest of the edges of its box on it, from the rails to its roof
        let mut lowest = f64::MAX;
        for across in [-0.5 * self.shape.width, 0.5 * self.shape.width] {
            for height in [0.0, self.shape.height] {
                let edge = origin + tipped_left * across + tipped_up * height - self.position;
                lowest = min(lowest, edge.dot(up));
            }
        }
        if lowest < 0.0 {
            origin -= up * lowest;
        }
        self.pose = BodyPose {
            position: origin,
            front,
            left: tipped_left,
            up: tipped_up,
            ..self.pose
        };
    }
}
