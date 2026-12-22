// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/derailment.cpp
//! The criteria of a vehicle leaving the rails, as plain functions of what the vehicle and the track under it are like, so
//! the collisions and the buckled track can use them as well as the speed in a curve does.
//!
//! Two ways off the rails:
//!
//! * **Overturning**: the lateral acceleration the cant doesn't balance, `a = v^2 / R - g * sin(cant)`, takes the load off
//!   the inner wheels; the unloading ratio `D = dQ / Q = 2 / s * a / g * (h + s_flex * (h - h_c))` reaches 1 when they lift.
//!   `s` is the distance between the contact points of the wheels, `h` the height of the centre of gravity, `s_flex` and
//!   `h_c` the flexibility coefficient and the roll centre height of the suspension, which lets the body lean out of the
//!   curve (the reference values of the kinematic gauge, EN 15273-2 / UIC 505-1). The body sways on top of that: a lateral
//!   vibration of 0.05 g at speed (as Kunieda's overturning formula of the Japanese railways adds one) and what the uneven
//!   track adds.
//! * **Flange climbing**: the ratio of the lateral to the vertical force of the flanging wheel, Y / Q, over Nadal's limit
//!   `(tan d - mu) / (1 + mu * tan d)`. Y from the force the cant doesn't balance and the sideways part of the forces of the
//!   couplings in the curve, shared by the axles, plus the guiding force of the leading axle under its angle of attack; Q
//!   the static wheel load, with what the lateral forces at their heights move onto the wheel.
//!
//! Either has to hold over a stretch of track, not at an instant ([`Monitor`]): EN 14363 takes the Y / Q of a 2 m sliding
//! window, so a peak shorter than that, or the length of a simulation step, doesn't derail the vehicle.

mod limits;
mod monitor;
mod notice;

pub use limits::{
    TRUSTED_LIMIT_FACTOR, TRUSTED_LIMIT_MARGIN, curve_limit, curve_speed, held_back_report,
    limit_answers_for, limit_too_high, limited_verdict, trusted_speed, without_track_faults,
};
pub use monitor::{
    Monitor, OFF_RAILS_FRICTION, OVERTURNED_FRICTION, Outcome, Stretch, Verdict, WINDOW, climbing_speed,
    report,
};
pub use notice::{Notice, Reason, derailed_name};

use crate::num::{clamp, max, min};
use rsz_core::math;
use rsz_core::{ByEnd, GRAVITY};
use serde::{Deserialize, Serialize};

/// The width of the rail head, which with the gauge gives the distance between the contact points of the wheels, m.
pub const RAIL_HEAD_WIDTH: f64 = 0.065;
/// Lateral vibration of the body on a good track, growing with the speed up to 100 km/h, m/s2.
pub const VIBRATION: f64 = 0.05 * GRAVITY;
/// 70 degrees, the flange of the S1002 and the Polish 1:40 profiles, rad.
#[allow(clippy::excessive_precision)]
pub const FLANGE_ANGLE: f64 = 1.2217304763960306;
/// The limit of Y / Q: Nadal with 70 degrees and a friction of 0.36 on a dry rail; the limit of EN 14363 for the flange
/// climbing test in a tight curve on a twisted track. Its 0.8 for the tests on the line is that with a margin for the
/// acceptance of a vehicle, and a simulator wants the derailment itself.
pub const CLIMBING_LIMIT: f64 = 1.2;
/// Friction of the tread of the inner wheel of the leading axle, the guiding force it gives under the angle of attack.
pub const TREAD_FRICTION: f64 = 0.3;
/// Angle of attack at which the creep force of the tread saturates, rad.
pub const SATURATED_ATTACK: f64 = 0.005;
/// Height of the buffers and the couplings above the rail (UIC: 940 to 1065 mm), m.
pub const BUFFER_HEIGHT: f64 = 1.0;
/// Share of the vehicle that follows the short waves of an uneven track: the wheelsets and the bogies, the body not.
pub const UNEVEN_SHARE: f64 = 0.3;
/// And the long wave of a buckle, which the body follows whole, as it does the curve.
pub const BUCKLE_SHARE: f64 = 1.0;

/// A curve with a radius under this is taken for a straight track, m.
const STRAIGHT: f64 = 1e-3;

fn curved(radius: f64) -> bool {
    radius.abs() > STRAIGHT
}

/// The distance between the contact points of the wheels of a wheelset \[m\]: the gauge and the width of the rail head
/// (1.5 m on the standard gauge).
pub fn contact_spacing(gauge: f64) -> f64 {
    gauge + RAIL_HEAD_WIDTH
}

/// The suspension of the body, by default of the reference vehicle of the kinematic gauge (EN 15273-2, UIC 505-1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suspension {
    /// Roll of the body to the angle of the force on it (s0).
    pub flexibility: f64,
    /// Height of the roll centre above the rail (h_c0), m.
    pub roll_centre: f64,
}

impl Default for Suspension {
    fn default() -> Self {
        Self {
            flexibility: 0.4,
            roll_centre: 0.5,
        }
    }
}

/// The height the lateral force on the body acts at, with the lean of the body on its suspension, m.
fn leaning_height(centre_of_gravity: f64, suspension: &Suspension) -> f64 {
    centre_of_gravity + suspension.flexibility * max(0.0, centre_of_gravity - suspension.roll_centre)
}

/// What the vehicle is, for its centre of gravity when its definition gives none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehicleClass {
    /// A locomotive, a motor car of a unit.
    Powered,
    /// A coach, a wagon.
    Unpowered,
}

/// The height of the body as the criteria take it: up to 2 m in the definition is the height of the floor, the older
/// meaning of the key, and a 4 m high body is taken then.
fn body_height(given: f64) -> f64 {
    if given > 2.0 { given } else { 4.0 }
}

/// Height of the centre of gravity of the empty vehicle above the rail \[m\], from the height of the body: 0.38 of it for a
/// locomotive or a motor car, 0.35 for a coach or a wagon (EU07: 1.65 m, the 430W coal wagon: 1.13 m, a 4 m high coach:
/// 1.4 m).
pub fn default_centre_of_gravity(height: f64, class: VehicleClass) -> f64 {
    body_height(height)
        * match class {
            VehicleClass::Powered => 0.38,
            VehicleClass::Unpowered => 0.35,
        }
}

/// The load raises the centre of gravity: the load lies on the floor, its centre half way up to the share of the height of
/// the body above the floor it fills (the share of the load it can take), and the heights weigh with the masses, m.
pub fn loaded_centre_of_gravity(
    empty_height: f64,
    empty_mass: f64,
    load_mass: f64,
    load_share: f64,
    floor: f64,
    height: f64,
) -> f64 {
    if load_mass <= 0.0 || empty_mass + load_mass <= 0.0 {
        return empty_height;
    }
    let body = body_height(height);
    // a floor not given (or the older meaning of the keys) is that of a wagon
    let floor = if floor > 0.3 { floor } else { 1.2 };
    let load = floor + 0.5 * max(0.0, body - floor) * clamp(load_share, 0.0, 1.0);
    (empty_height * empty_mass + load * load_mass) / (empty_mass + load_mass)
}

/// The lateral acceleration \[m/s2\] the cant doesn't balance, positive out of the curve: `v^2 / R - g sin(cant)`. The sign
/// of the radius and of the cant is left out: the cant lifts the outer rail of a curve. On a straight piece of a transition
/// the cant leans the vehicle into the curve to come.
pub fn unbalanced_acceleration(velocity: f64, radius: f64, cant: f64) -> f64 {
    let cant = GRAVITY * math::sin(cant.abs());
    if !curved(radius) {
        return -cant;
    }
    velocity * velocity / radius.abs() - cant
}

/// `D = dQ / Q` of the wheels on the inner side, at the lateral acceleration \[m/s2\].
pub fn unloading_ratio(
    acceleration: f64,
    centre_of_gravity: f64,
    contact_spacing: f64,
    suspension: &Suspension,
) -> f64 {
    2.0 / contact_spacing * acceleration.abs() / GRAVITY * leaning_height(centre_of_gravity, suspension)
}

/// The lateral acceleration \[m/s2\] which lifts the inner wheels off the rail (D = 1).
pub fn overturning_acceleration(
    centre_of_gravity: f64,
    contact_spacing: f64,
    suspension: &Suspension,
) -> f64 {
    GRAVITY * contact_spacing / (2.0 * leaning_height(centre_of_gravity, suspension))
}

/// The lateral vibration of the body at the speed \[m/s\], m/s2.
pub fn body_vibration(velocity: f64) -> f64 {
    VIBRATION * min(1.0, velocity.abs() / (100.0 / 3.6))
}

/// The speed \[m/s\] at which the vehicle overturns in a curve of the radius \[m\] and the cant \[rad\], on a good track; 0 on
/// a straight one.
pub fn overturning_speed(radius: f64, cant: f64, centre_of_gravity: f64, gauge: f64) -> f64 {
    if !curved(radius) {
        return 0.0;
    }
    let vehicle = VehicleState {
        mass: 1.0,
        centre_of_gravity,
        ..VehicleState::default()
    };
    let track = TrackState {
        radius,
        cant,
        gauge,
        ..TrackState::default()
    };
    let spacing = contact_spacing(gauge);
    // the unloading grows with the speed: halve the range until the speed of D = 1 is found
    let mut low = 0.0;
    let mut high = 200.0;
    for _ in 0..60 {
        let middle = 0.5 * (low + high);
        let acceleration = body_acceleration(&vehicle, &track, middle);
        // below the balancing speed the cant leans the vehicle the other way
        let outwards = unbalanced_acceleration(middle, radius, cant) > 0.0;
        if outwards
            && unloading_ratio(acceleration, centre_of_gravity, spacing, &Suspension::default()) >= 1.0
        {
            high = middle;
        } else {
            low = middle;
        }
    }
    high
}

/// Nadal's limit of Y / Q for the flange angle \[rad\] and the friction of the flange on the rail.
pub fn nadal_limit(flange_angle: f64, friction: f64) -> f64 {
    let slope = math::tan(flange_angle);
    (slope - friction) / (1.0 + friction * slope)
}

/// One end of the vehicle in a train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndForce {
    /// Force of the coupling along the vehicle, pushing in; negative pulls out, N.
    pub compression: f64,
    /// Length of the vehicle at that end, 0 without one, m.
    pub other_length: f64,
}

/// The vehicle as the flange climbing sees it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleState {
    /// With the load, without the rotating masses, kg.
    pub mass: f64,
    pub axles: u32,
    /// Over the buffers, m.
    pub length: f64,
    /// The wheelbase of a bogie, or of the vehicle without bogies, m.
    pub axle_base: f64,
    /// m.
    pub centre_of_gravity: f64,
    pub ends: ByEnd<EndForce>,
}

impl Default for VehicleState {
    fn default() -> Self {
        Self {
            mass: 0.0,
            axles: 4,
            length: 0.0,
            axle_base: 0.0,
            centre_of_gravity: 1.5,
            ends: ByEnd::default(),
        }
    }
}

/// The damage flags of a track, as the sceneries give them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrackDamage(pub i32);

impl TrackDamage {
    /// A worn rail.
    pub const RAIL_WEAR: Self = Self(2);
    /// A loose rail.
    pub const FREE_RAIL: Self = Self(4);
    /// A thin rail.
    pub const THIN_RAIL: Self = Self(8);
    /// A bent rail.
    pub const RAIL_BEND: Self = Self(16);
    /// No rails: a derailer its event closed, or a track laid without them; the vehicle runs off it.
    pub const NO_RAIL: Self = Self(128);

    /// Any of the flags is set.
    pub fn has(self, flag: Self) -> bool {
        self.0 & flag.0 != 0
    }
}

/// Whether an axle on a track has no rails under it, so that the vehicle runs off them, wherever the axle is, the leading
/// one in the direction of travel first.
///
/// `rail` tells a railway track from a road or a river. `past_free_end` is the piece made past the free end of a track
/// (category flag 0x80): the vehicle runs onto it by the axle it is tied to only (the trailing one, which the events go
/// with), so that a vehicle stood over the free end of its track, a trainset reaching past it, isn't put off the rails at
/// the start.
pub fn rails_missing(damage: TrackDamage, rail: bool, past_free_end: bool) -> bool {
    damage.has(TrackDamage::NO_RAIL) && rail && !past_free_end
}

/// The track under the vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackState {
    /// 0 on a straight one, m.
    pub radius: f64,
    /// rad.
    pub cant: f64,
    /// m.
    pub gauge: f64,
    /// The lateral curvature of the unevenness under the vehicle, 1/m.
    pub uneven_curvature: f64,
    /// The cross level unevenness of the track, mm.
    pub uneven_cross: f64,
    /// The curvature a buckle of the track adds under the vehicle: positive bending with the curve, on a straight track
    /// either way, 1/m.
    pub buckle_curvature: f64,
    pub damage: TrackDamage,
}

impl Default for TrackState {
    fn default() -> Self {
        Self {
            radius: 0.0,
            cant: 0.0,
            gauge: 1.435,
            uneven_curvature: 0.0,
            uneven_cross: 0.0,
            buckle_curvature: 0.0,
            damage: TrackDamage::default(),
        }
    }
}

/// What the state of the track does to the lateral forces and the wheel loads.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackCondition {
    /// Multiplier of the sway of the vehicle and of the short waves of an uneven track.
    pub lateral: f64,
    /// Share of the wheel load the twist of the track (its cross level) takes off.
    pub unloading: f64,
}

/// The condition of a track.
///
/// The flags make the ride rougher: the sway of the vehicles and the short waves of the track grow, the curve and the cant
/// stay what they are. Sceneries set them for the jolts of a worn track, not for broken rails. A loose rail sways the
/// vehicles 1.4 times as much, as the legacy criterion had it.
pub fn condition_of(track: &TrackState) -> TrackCondition {
    let has = |flag| f64::from(u8::from(track.damage.has(flag)));
    TrackCondition {
        lateral: 1.0
            + 0.4 * has(TrackDamage::FREE_RAIL)
            + 0.5 * has(TrackDamage::RAIL_BEND)
            + 0.1 * has(TrackDamage::RAIL_WEAR)
            + 0.1 * has(TrackDamage::THIN_RAIL),
        // the twist of the track lifts a wheel: 1 % of its load for each mm of cross level, up to the 0.6 the twist test
        // of EN 14363 lets the load drop by
        unloading: min(0.6, 0.01 * max(0.0, track.uneven_cross)),
    }
}

/// The curvature of the line under the vehicle \[1/m\], positive towards the centre of the curve: the curve, and a buckle on
/// it. Negative where a buckle bends the line the other way more than the curve does.
pub fn line_curvature(track: &TrackState) -> f64 {
    let buckle = BUCKLE_SHARE * track.buckle_curvature;
    if !curved(track.radius) {
        return buckle.abs();
    }
    1.0 / track.radius.abs() + buckle
}

/// The lateral acceleration \[m/s2\] the cant doesn't balance on that line, positive out of the curve:
/// [`unbalanced_acceleration`] with a buckle.
pub fn line_acceleration(track: &TrackState, velocity: f64) -> f64 {
    if track.buckle_curvature == 0.0 {
        return unbalanced_acceleration(velocity, track.radius, track.cant);
    }
    // bent against the curve, out of the bend is into the curve, where the cant leans the vehicle too
    velocity * velocity * line_curvature(track) - GRAVITY * math::sin(track.cant.abs())
}

/// The angle \[rad\] between the vehicle and the line of the force of the coupling at the end, in a curve: half the angle
/// between the two vehicles, whose middles are half their lengths apart along the curve.
pub fn coupling_angle(length: f64, other_length: f64, radius: f64) -> f64 {
    if !curved(radius) || other_length <= 0.0 {
        return 0.0;
    }
    (length + other_length) / (4.0 * radius.abs())
}

/// The acceleration \[m/s2\] of what moves with the track sideways, besides the curve: the sway of the body and the short
/// waves of an uneven track.
fn dynamic_acceleration(track: &TrackState, velocity: f64) -> f64 {
    body_vibration(velocity) + UNEVEN_SHARE * velocity * velocity * track.uneven_curvature.abs()
}

/// The sideways force of the couplings of both ends on the vehicle, positive out of the curve \[N\]: pushed in, the ends go
/// out of the curve, pulled out, they go into it.
fn coupling_force(vehicle: &VehicleState, track: &TrackState) -> f64 {
    let mut force = 0.0;
    for end in rsz_core::End::BOTH {
        let end = &vehicle.ends[end];
        force += end.compression * math::sin(coupling_angle(vehicle.length, end.other_length, track.radius));
    }
    force
}

/// The forces of the flanging wheel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WheelForces {
    /// The lateral force on the vehicle, positive out of the curve, N.
    pub lateral: f64,
    /// Lateral force of the flanging wheel, N.
    pub y: f64,
    /// Its vertical force, N.
    pub q: f64,
}

impl WheelForces {
    /// Y / Q. A wheel lifted off the rail with a force on it is past any limit; no force at all (a vehicle without a mass)
    /// none.
    pub fn ratio(&self) -> f64 {
        if self.q > 0.0 {
            self.y / self.q
        } else if self.y > 0.0 {
            1e9
        } else {
            0.0
        }
    }
}

/// The forces of the flanging wheel of the leading axle, at the speed \[m/s\].
pub fn flange_forces(vehicle: &VehicleState, track: &TrackState, velocity: f64) -> WheelForces {
    if vehicle.mass <= 0.0 {
        return WheelForces::default();
    }
    let axles = f64::from(vehicle.axles.max(1));
    let condition = condition_of(track);
    let spacing = contact_spacing(track.gauge);
    let height = leaning_height(vehicle.centre_of_gravity, &Suspension::default());
    let static_load = vehicle.mass * GRAVITY / (2.0 * axles);

    let inertia = vehicle.mass * line_acceleration(track, velocity);
    let couplings = coupling_force(vehicle, track);
    let quasistatic = inertia + couplings;
    // the sway and the uneven track push the worst way: towards the rail the vehicle already leans on
    let direction = if quasistatic >= 0.0 { 1.0 } else { -1.0 };
    let dynamic = vehicle.mass * dynamic_acceleration(track, velocity) * condition.lateral;
    let lateral: f64 = direction * (quasistatic.abs() + dynamic);

    // the leading axle meets the rail at an angle in a curve, the creep force of its inner wheel at most the friction
    let mut guiding = 0.0;
    let curvature = line_curvature(track).abs();
    if curvature > 0.0 {
        let attack = 0.5 * vehicle.axle_base * curvature;
        guiding = TREAD_FRICTION * static_load * min(1.0, attack / SATURATED_ATTACK);
    }

    // the lateral forces at their heights move the load onto the wheels they push towards
    let moment = direction * (inertia * height + couplings * BUFFER_HEIGHT) + dynamic * height;
    let shift = moment / (spacing * axles);
    WheelForces {
        lateral,
        y: lateral.abs() / axles + guiding,
        q: max(0.0, (static_load + shift) * (1.0 - condition.unloading)),
    }
}

/// The lateral acceleration of the body the overturning goes by \[m/s2\]: what the cant doesn't balance, the sideways pull of
/// the couplings, the vibration and the uneven track, by the state of the track.
pub fn body_acceleration(vehicle: &VehicleState, track: &TrackState, velocity: f64) -> f64 {
    if vehicle.mass <= 0.0 {
        return 0.0;
    }
    let height = leaning_height(vehicle.centre_of_gravity, &Suspension::default());
    // the couplings pull at the height of the buffers: as much of a lean as their moment gives
    let moment = vehicle.mass * line_acceleration(track, velocity) * height
        + coupling_force(vehicle, track) * BUFFER_HEIGHT;
    moment.abs() / (vehicle.mass * height)
        + dynamic_acceleration(track, velocity) * condition_of(track).lateral
}

#[cfg(test)]
mod tests;
