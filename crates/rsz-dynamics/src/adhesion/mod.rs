// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/wheelsetadhesion.cpp
//! The adhesion of each wheelset of a vehicle by the creep force law of Polach (O. Polach, "Creep forces in simulations of
//! traction vehicles running on adhesion limit", Wear 258 (2005)).
//!
//! Each wheelset turns at its own speed: its slip against the rail, the speed of its rim less that of the vehicle, follows
//! the moment of its motor and its brake against the creep force of the rail, solved implicitly, the law being steep at a
//! small slip. The normal load of each wheelset is its share of the weight, less or more by the tractive force acting at the
//! height of the couplers against the bogie pivots (between the bogies) and at the height of the pivots against the rails
//! (within a bogie). The wheelsets follow the common acceleration of the vehicle without a moment of their own, the reduced
//! mass of the vehicle carrying it.

use crate::num::{clamp, lerp, max, min};
use rsz_core::math;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// The friction of a dry rail the parameters of the dry law go with, that of the track.
pub const DRY_FRICTION: f64 = 0.15;
/// The speed the creep is taken against at the least, m/s.
pub const MIN_CREEP_SPEED: f64 = 0.5;
/// The slip velocity over which a wheelset slips, m/s.
pub const SLIP_VELOCITY: f64 = 0.25;
/// The speed of the rim under which a braked wheelset holds still, m/s.
pub const LOCK_SPEED: f64 = 0.02;
/// No vehicle has more wheelsets than that; a definition may ask for any.
pub const MAX_WHEELSETS: usize = 64;

/// The parameters of the law for a state of the rail (Polach, table 2).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RailLaw {
    /// The friction coefficient at no slip.
    pub mu0: f64,
    /// The reduction of the gradient of the tangential stress in the area of adhesion.
    pub k_a: f64,
    /// And in the area of slip.
    pub k_s: f64,
    /// The ratio of the friction at an infinite slip velocity to `mu0`.
    pub a: f64,
    /// How fast the friction falls with the slip velocity, s/m.
    pub b: f64,
}

impl RailLaw {
    /// A dry rail.
    pub const DRY: Self = Self {
        mu0: 0.55,
        k_a: 1.0,
        k_s: 0.4,
        a: 0.4,
        b: 0.6,
    };
    /// A wet one.
    pub const WET: Self = Self {
        mu0: 0.30,
        k_a: 0.30,
        k_s: 0.10,
        a: 0.40,
        b: 0.20,
    };

    /// The coefficient of the creep force by the creep and the slip velocity \[m/s\], with the sign of the creep.
    pub fn coefficient(&self, creep: f64, slip_velocity: f64, reference_creep: f64) -> f64 {
        let mu = self.mu0 * ((1.0 - self.a) * math::exp(-self.b * slip_velocity.abs()) + self.a);
        let epsilon = creep.abs() / reference_creep;
        let adhesion = self.k_a * epsilon / (1.0 + (self.k_a * epsilon) * (self.k_a * epsilon));
        let f = 2.0 / PI * (adhesion + math::atan(self.k_s * epsilon));
        if creep >= 0.0 { mu * f } else { -mu * f }
    }
}

impl Default for RailLaw {
    fn default() -> Self {
        Self::DRY
    }
}

/// The adhesion of a vehicle as defined (`Wheels: AdhesionModel=Polach`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdhesionConfig {
    pub dry: RailLaw,
    pub wet: RailLaw,
    /// Added to `mu0` with the sand.
    pub sand_mu0: f64,
    /// The creep the shape of the law goes by.
    pub reference_creep: f64,
    /// Of the couplers over the rail, m.
    pub coupler_height: f64,
    /// Of the bogie pivots over the rail; `None`, the radius of the wheels, m.
    pub pivot_height: Option<f64>,
    /// Between the bogie pivots; `None`, that of the vehicle, m.
    pub pivot_base: Option<f64>,
    /// Between the outer wheelsets of a bogie; `None`, that of the vehicle, m.
    pub bogie_base: Option<f64>,
    /// `mu0` falling with the speed of the vehicle.
    pub speed: Option<SpeedLaw>,
}

impl Default for AdhesionConfig {
    fn default() -> Self {
        Self {
            dry: RailLaw::DRY,
            wet: RailLaw::WET,
            sand_mu0: 0.10,
            reference_creep: 0.004,
            coupler_height: 1.06,
            pivot_height: None,
            pivot_base: None,
            bogie_base: None,
            speed: None,
        }
    }
}

/// The friction falling with the speed of the vehicle as the design adhesion of a traction book has it,
/// `mu(V) = A + B / (C + V)`, V in km/h, taken relative to its value standing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedLaw {
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

/// A figure of 0 or less counts as not given.
fn given(value: Option<f64>) -> Option<f64> {
    value.filter(|value| *value > 0.0)
}

impl AdhesionConfig {
    /// The share of `mu0` at the speed \[m/s\].
    pub fn speed_factor(&self, speed: f64) -> f64 {
        let Some(SpeedLaw { a, b, c }) = self.speed else {
            return 1.0;
        };
        if b <= 0.0 || c <= 0.0 {
            return 1.0;
        }
        let v = 3.6 * speed.abs();
        (a + b / (c + v)) / (a + b / c)
    }

    /// The parameters of the law for the friction of the track: `mu0` in proportion to it, the shape from that of a wet rail
    /// at the friction of the wet law to that of a dry one at the friction of a dry rail; with the sand `mu0` more.
    pub fn rail(&self, friction: f64, sand: bool) -> RailLaw {
        let condition = max(friction, 0.0) / DRY_FRICTION;
        let wet_condition = if self.dry.mu0 > 0.0 {
            self.wet.mu0 / self.dry.mu0
        } else {
            0.0
        };
        let share = if wet_condition < 1.0 {
            clamp((condition - wet_condition) / (1.0 - wet_condition), 0.0, 1.0)
        } else {
            1.0
        };
        let mut rail = RailLaw {
            mu0: self.dry.mu0 * condition,
            k_a: lerp(self.wet.k_a, self.dry.k_a, share),
            k_s: lerp(self.wet.k_s, self.dry.k_s, share),
            a: lerp(self.wet.a, self.dry.a, share),
            b: lerp(self.wet.b, self.dry.b, share),
        };
        if sand {
            // the sand helps a slippery rail up to a dry one, not a dry one further
            rail.mu0 = max(rail.mu0, min(rail.mu0 + self.sand_mu0, self.dry.mu0));
        }
        rail
    }
}

/// How the wheelsets share the tractive force where their motors don't share it alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForceShares<'a> {
    /// Of each wheelset; of any other count than that of the wheelsets, the powered ones carry the force alike.
    pub shares: &'a [f64],
    /// What the shares are divided by.
    pub divisor: f64,
}

/// What a step of the wheelsets goes by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdhesionInput<'a> {
    /// Of the vehicle along its axis, m/s.
    pub speed: f64,
    /// Of the wheels, m.
    pub radius: f64,
    /// Of a wheelset with what turns with it, kg m2.
    pub inertia: f64,
    /// Of the vehicle on its wheelsets, N.
    pub weight: f64,
    pub wheelsets: usize,
    /// The first ones.
    pub powered: usize,
    /// Of the motors together at the rims, along the axis of the vehicle, N.
    pub tractive_force: f64,
    /// Of the brakes together at the rims, against the turning, N.
    pub brake_force: f64,
    pub rail: RailLaw,
    /// s.
    pub dt: f64,
    /// Of the vehicle, taken without one in the definition of the adhesion; 0 as well, no transfer of the load, m.
    pub pivot_base: f64,
    /// Of the vehicle, taken without one in the definition of the adhesion, m.
    pub bogie_base: f64,
    /// `None`: the powered wheelsets carry the force alike.
    pub force_shares: Option<ForceShares<'a>>,
}

impl Default for AdhesionInput<'_> {
    fn default() -> Self {
        Self {
            speed: 0.0,
            radius: 0.5,
            inertia: 0.0,
            weight: 0.0,
            wheelsets: 1,
            powered: 1,
            tractive_force: 0.0,
            brake_force: 0.0,
            rail: RailLaw::DRY,
            dt: 0.0,
            pivot_base: 0.0,
            bogie_base: 0.0,
            force_shares: None,
        }
    }
}

/// A wheelset after the last step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wheelset {
    /// The slip velocity, the speed of its rim less that of the vehicle, m/s.
    pub slip: f64,
    /// Its normal load, N.
    pub load: f64,
    /// Its creep force, N.
    pub force: f64,
}

/// The wheelsets of a vehicle, the first one at its front.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WheelsetAdhesion {
    wheelsets: Vec<Wheelset>,
}

/// The creep of a slip velocity at the speed of the vehicle.
fn creep_of(slip_velocity: f64, speed: f64) -> f64 {
    slip_velocity / max(speed.abs(), MIN_CREEP_SPEED)
}

/// A step of a wheelset: what its implicit equation goes by.
struct WheelsetStep<'a> {
    input: &'a AdhesionInput<'a>,
    reference_creep: f64,
    /// N.
    load: f64,
    /// Of its motor, N m.
    moment: f64,
    /// Of its brake, against the turning, N m.
    brake_moment: f64,
    /// The slip velocity before the step, m/s.
    slip: f64,
    /// The way the brake acts against.
    brake_sign: f64,
}

impl WheelsetStep<'_> {
    fn force(&self, slip: f64) -> f64 {
        self.input
            .rail
            .coefficient(creep_of(slip, self.input.speed), slip, self.reference_creep)
            * self.load
    }

    /// The residual of the implicit Euler step of the slip velocity: J/r (w - wk)/dt - M + r T(w) + Mb.
    fn residual(&self, slip: f64) -> f64 {
        self.input.inertia / (self.input.radius * self.input.dt) * (slip - self.slip) - self.moment
            + self.input.radius * self.force(slip)
            + self.brake_moment * self.brake_sign
    }

    /// The root of the residual nearest to the slip velocity before the step: bracketed going away from it, then halved.
    fn nearest_root(&self) -> f64 {
        let start = self.residual(self.slip);
        if start == 0.0 {
            return self.slip;
        }
        let direction = if start > 0.0 { -1.0 } else { 1.0 };
        let mut width = 1e-4 + 1e-4 * self.slip.abs();
        let mut low = self.slip;
        let mut high = self.slip + direction * width;
        while self.residual(high) * start > 0.0 && width < 1e3 {
            low = high;
            width *= 2.0;
            high = self.slip + direction * width;
        }
        for _ in 0..60 {
            let middle = 0.5 * (low + high);
            if self.residual(middle) * start > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        0.5 * (low + high)
    }

    /// The slip velocity after the step.
    fn solve(mut self) -> f64 {
        let before = self.slip;
        let speed = self.input.speed;
        let rim = speed + before;
        let driving = self.moment - self.input.radius * self.force(before);
        if self.brake_moment > 0.0 && rim.abs() < LOCK_SPEED && driving.abs() <= self.brake_moment {
            // held by its brake
            return -speed;
        }
        self.brake_sign = if rim > 0.0 || (rim == 0.0 && driving > 0.0) {
            1.0
        } else {
            -1.0
        };
        let after = self.nearest_root();
        if self.brake_moment > 0.0 && rim != 0.0 && (speed + after) * rim < 0.0 {
            // the brake doesn't turn it the other way
            return -speed;
        }
        after
    }
}

impl WheelsetAdhesion {
    /// The normal load \[N\] of the wheelset of so many ones by the tractive force.
    fn load(config: &AdhesionConfig, input: &AdhesionInput, count: usize, wheelset: usize) -> f64 {
        let share = input.weight / count as f64;
        let pivot_base = given(config.pivot_base).unwrap_or(input.pivot_base);
        let bogie_base = given(config.bogie_base).unwrap_or(input.bogie_base);
        if pivot_base <= 0.0 || count < 2 || !count.is_multiple_of(2) {
            return share;
        }
        let pivot_height = given(config.pivot_height).unwrap_or(input.radius);
        let per_bogie = count / 2;
        // between the bogies: the tractive force at the couplers against the pivots unloads the bogie it pulls towards
        let bogie_transfer =
            input.tractive_force * (config.coupler_height - pivot_height) / pivot_base / per_bogie as f64;
        // within a bogie: its tractive force at the rails against its pivot unloads the wheelset it pulls towards
        let place = |j: usize| {
            if per_bogie > 1 {
                bogie_base * (0.5 - j as f64 / (per_bogie - 1) as f64)
            } else {
                0.0
            }
        };
        let spread = (0..per_bogie).fold(0.0, |sum, j| sum + place(j) * place(j));
        let bogie = wheelset / per_bogie;
        let mut load = share
            + if bogie == 0 {
                -bogie_transfer
            } else {
                bogie_transfer
            };
        if spread > 0.0 {
            let first = bogie * per_bogie;
            let powered = input.powered.saturating_sub(first).min(per_bogie);
            let bogie_force = if input.powered > 0 {
                input.tractive_force * powered as f64 / input.powered as f64
            } else {
                0.0
            };
            load -= bogie_force * pivot_height * place(wheelset % per_bogie) / spread;
        }
        max(load, 0.05 * share)
    }

    /// A step: the force of all the wheelsets on the rails along the axis of the vehicle, N.
    pub fn update(&mut self, config: &AdhesionConfig, input: &AdhesionInput) -> f64 {
        if input.wheelsets == 0 || input.dt <= 0.0 || input.inertia <= 0.0 {
            return input.tractive_force;
        }
        let count = input.wheelsets.min(MAX_WHEELSETS);
        if self.wheelsets.len() != count {
            self.wheelsets = vec![Wheelset::default(); count];
        }
        let brake_moment = input.brake_force / count as f64 * input.radius;
        let shares = input.force_shares.filter(|shares| shares.shares.len() == count);
        let mut total = 0.0;
        for (k, wheelset) in self.wheelsets.iter_mut().enumerate() {
            let share = shares.and_then(|by| Some((*by.shares.get(k)?, by.divisor)));
            let moment = match share {
                Some((share, divisor)) => input.tractive_force * share / divisor * input.radius,
                None if k < input.powered => input.tractive_force / input.powered as f64 * input.radius,
                None => 0.0,
            };
            let load = Self::load(config, input, count, k);
            let slip = WheelsetStep {
                input,
                reference_creep: config.reference_creep,
                load,
                moment,
                brake_moment,
                slip: wheelset.slip,
                brake_sign: 1.0,
            }
            .solve();
            let force = input
                .rail
                .coefficient(creep_of(slip, input.speed), slip, config.reference_creep)
                * load;
            *wheelset = Wheelset { slip, load, force };
            total += force;
        }
        total
    }

    /// The wheelsets as rolling with the vehicle, no slip.
    pub fn reset(&mut self) {
        for wheelset in &mut self.wheelsets {
            wheelset.slip = 0.0;
        }
    }

    /// A wheelset slips: its slip velocity over [`SLIP_VELOCITY`].
    pub fn is_slipping(&self) -> bool {
        self.wheelsets
            .iter()
            .any(|wheelset| wheelset.slip.abs() > SLIP_VELOCITY)
    }

    /// The speed of the rims of the wheelsets together \[m/s\], the mean of them.
    pub fn rim_speed(&self, speed: f64) -> f64 {
        if self.wheelsets.is_empty() {
            return speed;
        }
        let slips = self
            .wheelsets
            .iter()
            .fold(0.0, |sum, wheelset| sum + wheelset.slip);
        speed + slips / self.wheelsets.len() as f64
    }

    /// The wheelsets after the last step.
    pub fn wheelsets(&self) -> &[Wheelset] {
        &self.wheelsets
    }
}

#[cfg(test)]
mod tests;
