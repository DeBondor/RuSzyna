// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/couplerphysics.cpp
//! The physical model of the coupling of two vehicles.
//!
//! Each vehicle end brings its buffers and its draw gear: progressive springs with friction hysteresis, pressed in
//! series against those of the other end. The coupling has play (slack) in tension, or pulls the buffers in when its
//! screw is tightened, and its steel link stretches for good past its yield force and breaks at its ultimate one, under
//! a steady pull or the jerk of a run-out of the slack.
//!
//! One [`PairState`] belongs to one coupling. In the C++ both vehicles keep a copy each and update it with the same gap;
//! here the pair is stepped once and the force is applied to both, the other way round for the other one.

mod rating;
mod spring;

pub use rating::{CouplerType, EndOverrides, Rating};
pub use spring::{Hysteresis, SeriesSplit, SpringCurve, series};

use crate::num::{clamp, in_series, max, min, reduced_mass};
use rsz_core::End;
use serde::{Deserialize, Serialize};

/// The transition between the loading and the unloading curve of a device, to the secant stiffness of the pair: the
/// friction holds the device stiffer than its springs until the force changes enough to slip it.
pub(crate) const TRANSITION_FACTOR: f64 = 3.0;

/// Steel link of the coupling (the screw coupling and the hook, the knuckle of an automatic coupler).
///
/// Elastic up to the yield force, stretched for good past it, broken at the ultimate force.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkStrength {
    /// The force it stretches for good past, N.
    pub yield_force: f64,
    /// The force it breaks at, N.
    pub ultimate: f64,
    /// The force each metre of the permanent stretch takes, N/m.
    pub hardening: f64,
    /// An articulated joint, or an end without a coupler set up, holds whatever.
    pub breakable: bool,
}

impl Default for LinkStrength {
    fn default() -> Self {
        Self {
            yield_force: f64::MAX,
            ultimate: f64::MAX,
            hardening: 1.0,
            breakable: false,
        }
    }
}

impl LinkStrength {
    /// The permanent elongation \[m\] after carrying the force, given the one it had.
    pub fn plastic_elongation(&self, force: f64, elongation: f64) -> f64 {
        if !self.breakable || force <= self.yield_force {
            return elongation;
        }
        max(elongation, (force - self.yield_force) / self.hardening)
    }

    /// The link as made: its yield and its ultimate force times the factor of [`strength_scatter`].
    pub fn scaled(mut self, factor: f64) -> Self {
        self.yield_force *= factor;
        self.ultimate *= factor;
        self
    }

    fn weaker_than(&self, other: &Self) -> bool {
        (self.ultimate, self.yield_force, self.hardening)
            <= (other.ultimate, other.yield_force, other.hardening)
    }
}

/// Peak force \[N\] of an elastic hit of two masses \[kg\] at the closing velocity \[m/s\] on a stop of the stiffness
/// \[N/m\]: the kinetic energy of their relative motion all goes into the stop.
pub fn impact_force(velocity: f64, stiffness: f64, mass1: f64, mass2: f64) -> f64 {
    if velocity <= 0.0 || mass1 <= 0.0 || mass2 <= 0.0 {
        return 0.0;
    }
    velocity * (stiffness * reduced_mass(mass1, mass2)).sqrt()
}

/// Spread of the strength of the couplings as made: 1.0 to 1.2 of the rated force, fixed for the end of the vehicle of
/// that name.
pub fn strength_scatter(name: &str, end: End) -> f64 {
    // FNV-1a
    let hash = name
        .bytes()
        .chain([end.index() as u8])
        .fold(14_695_981_039_346_656_037_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
        });
    // the 53 high bits, as a fraction
    let fraction = (hash >> 11) as f64 / 9_007_199_254_740_992.0;
    1.0 + 0.2 * fraction
}

/// What the model takes of one vehicle end.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndParameters {
    pub buffers: SpringCurve,
    pub draw_gear: SpringCurve,
    /// Play of the coupling in tension, m; negative for the buffers pressed in by a tightened screw coupling.
    pub slack: f64,
    /// Force of the unloading curve of the buffers to that of the loading one.
    pub buffers_unloading: f64,
    /// The same of the draw gear.
    pub draw_gear_unloading: f64,
    /// Viscous damping of the devices while pressed, N s/m.
    pub damping: f64,
    /// Stiffness of the steel parts of the end, past the travel of the springs, N/m.
    pub link_stiffness: f64,
    /// A hit on the buffers past their travel with this force crushes them, N.
    pub crush_force: f64,
    /// Coefficient of restitution of a hit on the springs gone solid: the steel of the housings and the underframe
    /// gives for good rather than springing back, so the vehicles share their momentum rather than pass it on.
    pub solid_restitution: f64,
    pub link: LinkStrength,
}

impl Default for EndParameters {
    fn default() -> Self {
        Self {
            buffers: SpringCurve::default(),
            draw_gear: SpringCurve::default(),
            slack: 0.0,
            buffers_unloading: 0.5,
            draw_gear_unloading: 0.5,
            damping: 0.0,
            link_stiffness: 1.0,
            crush_force: f64::MAX,
            solid_restitution: 0.2,
            link: LinkStrength::default(),
        }
    }
}

/// The share of the energy of the relative motion a hit on the solid springs of the two ends takes, 1 - e^2: the loss
/// [`crate::collision::elastic_hit`] goes by.
pub fn solid_hit_loss(first: &EndParameters, second: &EndParameters) -> f64 {
    // the collision needs some bounce left
    let restitution = clamp(
        0.5 * (first.solid_restitution + second.solid_restitution),
        0.05,
        0.95,
    );
    1.0 - restitution * restitution
}

/// The weaker of the links of the two ends, which gives first; the same whichever end asks.
pub fn weaker_link(first: &EndParameters, second: &EndParameters) -> LinkStrength {
    let link = if first.link.weaker_than(&second.link) {
        first.link
    } else {
        second.link
    };
    LinkStrength {
        // an articulated joint holds whatever the end of the other section is set up to
        breakable: first.link.breakable && second.link.breakable,
        ..link
    }
}

/// Which springs of the pair are at the end of their travel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stop {
    #[default]
    None,
    /// The draw gear went solid, pulled out.
    DrawGear,
    /// The buffers did, pressed in.
    Buffers,
}

/// State of the coupling of two vehicle ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PairState {
    pub draw_gear: Hysteresis,
    pub buffers: Hysteresis,
    /// Permanent elongation of the link, m; it adds to the slack until the vehicles are coupled again.
    pub elongation: f64,
    /// Between the ends at the last update, m.
    pub gap: f64,
    /// The stop reached at the last update.
    pub stop: Stop,
    /// What the springs carried at the stop, N.
    pub stop_force: f64,
}

/// What a step of a pair goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PairInput {
    /// Between the ends, m; negative with the buffers pressed in.
    pub gap: f64,
    /// How fast the gap grows, m/s.
    pub gap_rate: f64,
    pub coupled: bool,
    /// An adapter on either end: the buffers don't meet, the coupler takes the push alone.
    pub adapter: bool,
    /// The link can stretch and break (crash damage on).
    pub damage: bool,
    /// The ends of both crushed for good (see [`crate::collision`]): the buffers meet that much closer, m.
    pub crush: f64,
}

/// The forces of a pair in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PairResult {
    /// Between the ends, tension positive, N.
    pub force: f64,
    /// Carried by the link, N.
    pub tension: f64,
    /// Carried by the buffers, N.
    pub compression: f64,
    /// Of the buffers of the first end, m.
    pub buffers_deflection: f64,
    /// The link was pulled past its yield force.
    pub overloaded: bool,
    /// The link broke, it carries nothing now.
    pub broken: bool,
}

/// What a hit on the stop does to the ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImpactResult {
    /// Peak force of the hit, N.
    pub force: f64,
    /// The link broke under it.
    pub broken: bool,
    /// The buffers or the coupler of an end were crushed by it.
    pub crushed: bool,
}

/// The devices of both ends the pair presses.
struct PressedDevices {
    first: SpringCurve,
    second: SpringCurve,
    unloading: f64,
    damping: f64,
}

/// Those of both ends in series, or with an adapter on either end the device with the shorter travel alone, the one of
/// the automatic coupler which takes the push.
fn buffers_of(first: &EndParameters, second: &EndParameters, adapter: bool) -> PressedDevices {
    let unloading = 0.5 * (first.buffers_unloading + second.buffers_unloading);
    let damping = 0.5 * (first.damping + second.damping);
    let (one, other) = if !adapter {
        (first.buffers, second.buffers)
    } else if first.buffers.shorter_than(&second.buffers) {
        (first.buffers, SpringCurve::RIGID)
    } else {
        (second.buffers, SpringCurve::RIGID)
    };
    PressedDevices {
        first: one,
        second: other,
        unloading,
        damping,
    }
}

fn draw_gears_of(first: &EndParameters, second: &EndParameters) -> PressedDevices {
    PressedDevices {
        first: first.draw_gear,
        second: second.draw_gear,
        unloading: 0.5 * (first.draw_gear_unloading + second.draw_gear_unloading),
        damping: 0.5 * (first.damping + second.damping),
    }
}

#[derive(Default)]
struct PressedForce {
    /// With the friction and the damping, N.
    force: f64,
    /// Of the loading curve, N.
    curve_force: f64,
    /// Of the first device, m.
    first_deflection: f64,
    /// Both devices at the end of their travel.
    solid: bool,
}

/// The force of the devices pressed (or pulled) by the deflection growing at the rate.
fn press(devices: &PressedDevices, state: &mut Hysteresis, deflection: f64, rate: f64) -> PressedForce {
    if deflection <= 0.0 {
        state.reset();
        return PressedForce::default();
    }
    let split = series(&devices.first, &devices.second, deflection);
    let travel = devices.first.travel + devices.second.travel;
    let top = max(devices.first.end_force(), devices.second.end_force());
    let transition = TRANSITION_FACTOR * top / max(travel, 1e-3);
    let friction = state.update(
        deflection,
        split.force,
        devices.unloading * split.force,
        transition,
    );
    PressedForce {
        // a buffer pushes, a draw gear pulls, neither the other way round however fast they spring back
        force: max(0.0, friction + devices.damping * rate),
        curve_force: split.force,
        first_deflection: split.first,
        solid: deflection >= travel,
    }
}

impl PairState {
    /// A new coupling of the ends: the link adjusted (a screw coupling tightened anew), the draw gear released.
    pub fn couple(&mut self) {
        self.draw_gear.reset();
        self.elongation = 0.0;
    }

    /// The force between the first end and the second one at the gap.
    pub fn update(&mut self, first: &EndParameters, second: &EndParameters, input: &PairInput) -> PairResult {
        let mut result = PairResult::default();
        self.stop = Stop::None;
        self.stop_force = 0.0;

        let pulled = if input.coupled {
            let play = first.slack + second.slack + self.elongation;
            press(
                &draw_gears_of(first, second),
                &mut self.draw_gear,
                input.gap - play,
                input.gap_rate,
            )
        } else {
            self.draw_gear.reset();
            PressedForce::default()
        };
        let pushed = press(
            &buffers_of(first, second, input.adapter),
            &mut self.buffers,
            -input.gap - max(input.crush, 0.0),
            -input.gap_rate,
        );

        result.tension = pulled.force;
        result.compression = pushed.force;
        result.buffers_deflection = if input.adapter {
            0.0
        } else {
            pushed.first_deflection
        };
        if pulled.solid {
            self.stop = Stop::DrawGear;
            self.stop_force = pulled.curve_force;
        } else if pushed.solid {
            self.stop = Stop::Buffers;
            self.stop_force = pushed.curve_force;
        }

        if input.coupled {
            let link = weaker_link(first, second);
            result.overloaded = result.tension > link.yield_force;
            if input.damage && link.breakable && result.tension >= link.ultimate {
                result.broken = true;
                result.tension = 0.0;
                self.draw_gear.reset();
                if self.stop == Stop::DrawGear {
                    self.stop = Stop::None;
                }
            } else if input.damage {
                self.elongation = link.plastic_elongation(result.tension, self.elongation);
            }
        }

        result.force = result.tension - result.compression;
        self.gap = input.gap;
        result
    }

    /// The hit on the stop the pair went solid against at the last update, at the closing velocity \[m/s\], of the
    /// vehicles of the masses \[kg\]: stretches or breaks the link of a coupled pair, may crush the buffers.
    pub fn impact(
        &mut self,
        first: &EndParameters,
        second: &EndParameters,
        velocity: f64,
        mass1: f64,
        mass2: f64,
    ) -> ImpactResult {
        let mut result = ImpactResult::default();
        if self.stop == Stop::None || velocity <= 0.0 {
            return result;
        }
        let stiffness = in_series(first.link_stiffness, second.link_stiffness);
        result.force = self.stop_force + impact_force(velocity, stiffness, mass1, mass2);
        if self.stop == Stop::DrawGear {
            let link = weaker_link(first, second);
            result.broken = link.breakable && result.force >= link.ultimate;
            if !result.broken {
                self.elongation = link.plastic_elongation(result.force, self.elongation);
            }
        } else {
            result.crushed = result.force >= min(first.crush_force, second.crush_force);
        }
        result
    }
}

#[cfg(test)]
mod tests;
