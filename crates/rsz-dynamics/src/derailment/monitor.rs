// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/derailment.cpp
//! The criteria over the distance travelled, and what came of them.

use super::limits::lowest_speed;
use super::{
    CLIMBING_LIMIT, Suspension, TrackState, VehicleState, body_acceleration, contact_spacing, flange_forces,
    unloading_ratio,
};
use rsz_core::End;
use rsz_core::math;
use serde::{Deserialize, Serialize};

/// The distance a condition has to hold over: the window of EN 14363, m.
pub const WINDOW: f64 = 2.0;

/// The friction of a derailed vehicle sliding along on its wheels ploughing the sleepers and the ballast (with 0.3 a train
/// off the track at 130-150 km/h slid some 250 m, more than a derailment on soil gives).
pub const OFF_RAILS_FRICTION: f64 = 0.45;
/// The friction of one on its side digging into the ground.
pub const OVERTURNED_FRICTION: f64 = 0.7;

/// The distance travelled while a condition held, without a break. The same distance with any step: a step the condition
/// holds at counts with its whole length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stretch {
    distance: f64,
}

impl Stretch {
    /// True once the condition held over the window \[m\], given the distance of the step \[m\].
    pub fn update(&mut self, holds: bool, distance: f64, window: f64) -> bool {
        if !holds {
            self.distance = 0.0;
            return false;
        }
        self.distance += distance.abs();
        self.distance >= window
    }

    /// How far it held, m.
    pub fn distance(&self) -> f64 {
        self.distance
    }

    /// Starts anew.
    pub fn reset(&mut self) {
        self.distance = 0.0;
    }
}

/// How a vehicle left the rails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Outcome {
    /// It didn't.
    #[default]
    None,
    /// The flange climbed the rail: the vehicle runs off the rails, upright.
    OffRails,
    /// The vehicle fell over out of the curve.
    Overturned,
}

impl Outcome {
    /// The friction the vehicle slides along with.
    pub fn sliding_friction(self) -> f64 {
        match self {
            Outcome::OffRails => OFF_RAILS_FRICTION,
            Outcome::Overturned => OVERTURNED_FRICTION,
            Outcome::None => 0.0,
        }
    }
}

/// What the vehicle came to in a step, with the values the decision went by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub outcome: Outcome,
    /// D.
    pub unloading: f64,
    /// Y / Q.
    pub flange_ratio: f64,
    /// Of the body, m/s2.
    pub acceleration: f64,
}

/// Both criteria of a vehicle, step by step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    overturning: Stretch,
    climbing: Stretch,
}

impl Monitor {
    /// The step travelled the distance \[m\] at the speed \[m/s\]; the condition at its end goes for the whole of it.
    pub fn update(
        &mut self,
        vehicle: &VehicleState,
        track: &TrackState,
        velocity: f64,
        distance: f64,
    ) -> Verdict {
        let acceleration = body_acceleration(vehicle, track, velocity);
        let mut result = Verdict {
            outcome: Outcome::None,
            unloading: unloading_ratio(
                acceleration,
                vehicle.centre_of_gravity,
                contact_spacing(track.gauge),
                &Suspension::default(),
            ),
            flange_ratio: flange_forces(vehicle, track, velocity).ratio(),
            acceleration,
        };
        let overturns = self.overturning.update(result.unloading >= 1.0, distance, WINDOW);
        let climbs = self
            .climbing
            .update(result.flange_ratio >= CLIMBING_LIMIT, distance, WINDOW);
        if overturns {
            result.outcome = Outcome::Overturned;
        } else if climbs {
            result.outcome = Outcome::OffRails;
        }
        result
    }

    /// The vehicle set on the rails anew.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Neither criterion held over any distance yet: a step of no distance then changes nothing of the monitor and derails
    /// nothing, whatever it would find.
    pub fn is_idle(&self) -> bool {
        self.overturning.distance == 0.0 && self.climbing.distance == 0.0
    }
}

/// The lowest speed \[m/s\] from the one the cant balances at which the flange of the leading axle climbs the rail (Y / Q at
/// the climbing limit); `None` when it doesn't climb up to 200 m/s: a lone vehicle on a good track mostly overturns first,
/// its Y / Q goes to the ratio of the contact spacing to the height of the centre of gravity at speed.
pub fn climbing_speed(vehicle: &VehicleState, track: &TrackState) -> Option<f64> {
    lowest_speed(track, 200.0, |velocity| {
        flange_forces(vehicle, track, velocity).ratio() >= CLIMBING_LIMIT
    })
}

/// The name of a track in the log.
pub(super) fn track_or_none(name: &str) -> &str {
    if name.is_empty() { "(none)" } else { name }
}

/// What the criteria found at the speed \[m/s\], for the log: "overturned at 113 km/h on track t1, curve radius 300 m, cant
/// 0 mm: lateral acceleration ..., wheel unloading ..., Y/Q ... (mass ..., centre of gravity ..., couplings pushing ... /
/// ... kN, track damage ..., cross level ... mm)".
pub fn report(
    verdict: &Verdict,
    vehicle: &VehicleState,
    track: &TrackState,
    velocity: f64,
    track_name: &str,
) -> String {
    let cant = 1000.0 * contact_spacing(track.gauge) * math::sin(track.cant.abs());
    format!(
        "{} at {:.0} km/h on track {}, curve radius {:.0} m, cant {:.0} mm: lateral acceleration {:.2} m/s2, wheel \
         unloading {:.2}, Y/Q {:.2} (mass {:.1} t, centre of gravity {:.2} m, couplings pushing {:.0} / {:.0} kN, track \
         damage {}, cross level {:.0} mm)",
        if verdict.outcome == Outcome::Overturned {
            "overturned"
        } else {
            "derailed, the flange climbed the rail"
        },
        velocity.abs() * 3.6,
        track_or_none(track_name),
        track.radius.abs(),
        cant,
        verdict.acceleration,
        verdict.unloading,
        verdict.flange_ratio,
        vehicle.mass / 1000.0,
        vehicle.centre_of_gravity,
        vehicle.ends[End::Front].compression / 1000.0,
        vehicle.ends[End::Rear].compression / 1000.0,
        track.damage.0,
        track.uneven_cross
    )
}
