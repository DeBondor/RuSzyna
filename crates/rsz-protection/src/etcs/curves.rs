// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcscurves.h, physics/etcs/etcscurves.cpp
//! The speed and distance monitoring of the ETCS on board (UNISIG SUBSET-026 3.13): the braking of the train worked out from
//! the data the driver entered (the conversion model, 3.13.3), the braking curves to the targets ahead (3.13.8) and the
//! supervision limits drawn from them (3.13.9), with the fixed and default values of its appendix A.3.
//!
//! The distances are on the odometer of the train, the speeds in km/h, the decelerations in m/s2.

use rsz_core::GRAVITY;
use serde::{Deserialize, Serialize};

use super::types::{GradientStep, SpeedStep, TrainCategory, TrainData};

/// The fixed values of the supervision (SUBSET-026 A.3.1) and the national values (A.3.2) it uses.
pub mod values {
    /// \[s\] between the warning and the service brake intervention.
    pub const T_WARNING: f64 = 2.0;
    /// \[s\] the reaction of the driver between the permitted speed and the service brake intervention.
    pub const T_DRIVER: f64 = 4.0;
    /// \[s\] T_dispTTI: the time to indication is shown under it in the ceiling speed monitoring (3.13.10.3.10). It is shown
    /// as A_NVMAXREDADH 62 asks, which leaves the deceleration as it is: the simulator knows no reduced adhesion to limit it
    /// for.
    pub const DISP_TTI: f64 = 14.0;
    /// The integrated correction factor of the speed, the default national value.
    pub const KV_INT: f64 = 0.7;
    /// The integrated correction factor of the train length.
    pub const KR_INT: f64 = 0.9;
    /// The integrated correction factor of the brake build up time.
    pub const KT_INT: f64 = 1.1;
    /// \[%\] of the weight of the train.
    pub const ROTATING_MASS_MAX: f64 = 15.0;
    /// \[%\] of the weight of the train.
    pub const ROTATING_MASS_MIN: f64 = 2.0;
    /// \[km/h\] V_NVSHUNT. The speeds of the modes are as the PKP PLK has them (Ir-1a 2.18-2.22, Ir-1b 2.23-2.26), where the
    /// defaults of SUBSET-026 are 30, 40 and 30.
    pub const SHUNTING_SPEED: f64 = 25.0;
    /// \[km/h\] V_NVSTFF.
    pub const STAFF_RESPONSIBLE_SPEED: f64 = 40.0;
    /// \[km/h\] V_NVONSIGHT.
    pub const ON_SIGHT_SPEED: f64 = 40.0;
    /// \[km/h\] V_NVUNFIT: the lines without the ETCS take the trains in level 0 at 160 km/h at most (Ir-1b 7.3, 8.2), where
    /// the default of SUBSET-026 is 100.
    pub const UNFITTED_SPEED: f64 = 160.0;
    /// \[km/h\] V_NVLIMSUPERV, the default of SUBSET-026.
    pub const LIMITED_SUPERVISION_SPEED: f64 = 100.0;
    /// \[km/h\] V_NVREL: of an authority which gives none of its own. This and the values below are of the packet 3 of the PKP
    /// PLK (Gradowski, Bialon, Gryglas: Scenariusze operacyjne - zbior zasad funkcjonowania systemu ERTMS/ETCS, Instytut
    /// Kolejnictwa 2012), where the defaults of SUBSET-026 are 40 km/h, 30 km/h and 200 m.
    pub const RELEASE_SPEED: f64 = 20.0;
    /// \[km/h\] V_NVSUPOVTRP.
    pub const OVERRIDE_SPEED: f64 = 20.0;
    /// \[m\] D_NVPOTRP: no way back after a trip.
    pub const POST_TRIP_DISTANCE: f64 = 0.0;
    /// \[m\] D_NVOVTRP.
    pub const OVERRIDE_DISTANCE: f64 = 200.0;
    /// \[s\] T_NVOVTRP.
    pub const OVERRIDE_TIME: f64 = 60.0;
    /// \[s\] of the driver to acknowledge a level or a mode transition.
    pub const ACKNOWLEDGE_TIME: f64 = 5.0;
    /// \[m\] D_NVROLL.
    pub const ROLL_AWAY_DISTANCE: f64 = 2.0;
    /// \[s\] a system status message is shown for (ERA_ERTMS_015560 table 68).
    pub const MESSAGE_TIME: f64 = 30.0;
    /// \[s\] T_NVCONTACT: no message of the radio block centre for so long, the service brake (M_NVCONTACT 1) and
    /// "Communication error" (Ir-1b 18.2); the default of SUBSET-026 is none.
    pub const CONTACT_TIME: f64 = 20.0;
    /// \[km/h\] the most the driver may enter for the staff responsible mode: the PKP PLK raises it so far at a standstill
    /// (Ir-1b 16.5).
    pub const STAFF_RESPONSIBLE_SPEED_MOST: f64 = 160.0;
}

/// \[km/h\] of a braking curve as it's worked out.
const SPEED_STEP: f64 = 0.5;
/// \[m/s2\] a curve is worked out with at least, so it ends.
const LEAST_DECELERATION: f64 = 0.05;
/// The points a curve has at most, 2000 km/h of it. The data the driver enters needs 520; a saved state or a message which
/// says something absurd must not take the memory.
const MOST_POINTS: usize = 4000;

fn metres(speed: f64) -> f64 {
    speed / 3.6
}

fn kmh(speed: f64) -> f64 {
    speed * 3.6
}

/// `std::lerp`: exact at both ends and monotonic, which the plain formula isn't.
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let x = a + t * (b - a);
    if (t > 1.0) == (b > a) {
        if b < x { x } else { b }
    } else if b > x {
        x
    } else {
        b
    }
}

/// The margin above the permitted speed growing from `low` at `low_speed` to `high` at `high_speed` (3.13.9.2.3).
fn margin(speed: f64, low: f64, high: f64, low_speed: f64, high_speed: f64) -> f64 {
    if speed <= low_speed {
        return low;
    }
    (low + (high - low) / (high_speed - low_speed) * (speed - low_speed)).min(high)
}

/// \[km/h\] of the emergency brake intervention above the permitted speed (3.13.9.2).
pub fn ebi_margin(speed: f64) -> f64 {
    margin(speed, 7.5, 15.0, 110.0, 210.0)
}

/// \[km/h\] of the service brake intervention above the permitted speed (3.13.9.2).
pub fn sbi_margin(speed: f64) -> f64 {
    margin(speed, 5.5, 10.0, 110.0, 210.0)
}

/// \[km/h\] of the warning above the permitted speed (3.13.9.2).
pub fn warning_margin(speed: f64) -> f64 {
    margin(speed, 4.0, 5.0, 110.0, 140.0)
}

/// The coefficients of the polynomials of the basic deceleration above its first step, a3 a2 a1 a0, by the speed band
/// \[km/h\] they hold up to (A.3.7). The last band is open upwards.
const BANDS: [(f64, [f64; 4]); 5] = [
    (100.0, [-6.30e-07, 6.10e-05, 4.72e-03, 0.0663]),
    (120.0, [2.73e-07, -4.54e-06, 5.14e-03, 0.1300]),
    (150.0, [5.58e-08, -6.76e-06, 5.81e-03, 0.0479]),
    (180.0, [3.00e-08, -3.85e-06, 5.52e-03, 0.0480]),
    (f64::MAX, [3.23e-09, 1.66e-06, 5.06e-03, 0.0559]),
];

/// The basic deceleration of the brake percentage conversion model at the speed, for the brake percentage given (A.3.7).
pub fn basic_deceleration(speed: f64, lambda: f64) -> f64 {
    let lambda = lambda.clamp(30.0, 250.0);
    if speed <= 16.85 * rsz_core::math::pow(lambda, 0.428) {
        return 0.0075 * lambda + 0.076;
    }
    let a = BANDS
        .iter()
        .find(|(up_to, _)| speed <= *up_to)
        .unwrap_or(&BANDS[4])
        .1;
    ((a[0] * lambda + a[1]) * lambda + a[2]) * lambda + a[3]
}

/// The deceleration a gradient adds to the braking, negative downhill (3.13.4), per mille positive uphill.
pub fn gradient_deceleration(gradient: f64) -> f64 {
    // uphill the rotating mass takes the most of the help of the gradient, downhill the least of its push
    let rotating = if gradient >= 0.0 {
        values::ROTATING_MASS_MAX
    } else {
        values::ROTATING_MASS_MIN
    };
    GRAVITY * gradient / (1000.0 + 10.0 * rotating)
}

/// The gradient in force at the place, 0 where none is known.
pub fn gradient_at(gradients: &[GradientStep], location: f64) -> f64 {
    let mut gradient = 0.0;
    for step in gradients {
        if step.start > location {
            break;
        }
        gradient = step.gradient;
    }
    gradient
}

/// The lowest gradient, the sign taken into account, from `rear` to `front`: under a train with its head at `front`
/// (3.13.4.2).
pub fn lowest_gradient(gradients: &[GradientStep], rear: f64, front: f64) -> f64 {
    gradients
        .iter()
        .filter(|step| step.start > rear && step.start <= front)
        .fold(gradient_at(gradients, rear), |lowest, step| {
            lowest.min(step.gradient)
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BrakePosition {
    PassengerP,
    FreightP,
    FreightG,
}

fn quadratic(a: f64, b: f64, c: f64, length: f64) -> f64 {
    let x = length / 100.0;
    a + b * x + c * x * x
}

impl BrakePosition {
    fn of(category: TrainCategory) -> Self {
        match category {
            TrainCategory::FreightP => Self::FreightP,
            TrainCategory::FreightG => Self::FreightG,
            _ => Self::PassengerP,
        }
    }

    /// T_brake_basic_eb (A.3.8).
    fn basic_emergency_build_up(self, length: f64) -> f64 {
        match self {
            Self::PassengerP => quadratic(2.30, 0.0, 0.17, length.max(400.0)),
            Self::FreightP if length <= 900.0 => quadratic(2.30, 0.0, 0.17, length.max(400.0)),
            Self::FreightG if length <= 900.0 => quadratic(12.00, 0.0, 0.05, length),
            Self::FreightP | Self::FreightG => quadratic(-0.40, 1.60, 0.03, length),
        }
    }

    /// T_brake_basic_sb (A.3.9).
    fn basic_service_build_up(self, length: f64) -> f64 {
        if self == Self::PassengerP {
            return quadratic(3.00, 1.50, 0.10, length);
        }
        let length = if self == Self::FreightG {
            length.max(400.0)
        } else {
            length
        };
        if length <= 900.0 {
            quadratic(3.00, 2.77, 0.0, length)
        } else {
            quadratic(10.50, 0.32, 0.18, length)
        }
    }

    /// The correction of the build up time for a target not at a stop.
    fn kto(self) -> f64 {
        1.0 + if self == Self::FreightG { 0.16 } else { 0.20 }
    }
}

/// The braking of the train, from the data the driver entered, by the conversion model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrakeModel {
    /// As the driver entered it.
    pub train: TrainData,
    /// \[s\] of the vehicle, from the command of the brake to the traction gone.
    pub traction_cut_off: f64,
}

impl Default for BrakeModel {
    fn default() -> Self {
        Self {
            train: TrainData::default(),
            traction_cut_off: 1.0,
        }
    }
}

impl BrakeModel {
    /// A_brake_emergency.
    pub fn emergency_deceleration(&self, speed: f64) -> f64 {
        basic_deceleration(speed, self.train.brake_percentage)
    }

    /// A_brake_service.
    pub fn service_deceleration(&self, speed: f64) -> f64 {
        basic_deceleration(speed, self.train.brake_percentage.min(135.0))
    }

    /// The safe deceleration of the emergency brake on the gradient, A_safe.
    pub fn safe_deceleration(&self, speed: f64, gradient: f64) -> f64 {
        values::KV_INT * values::KR_INT * self.emergency_deceleration(speed) + gradient_deceleration(gradient)
    }

    /// The expected deceleration of the service brake on the gradient, A_expected.
    pub fn expected_deceleration(&self, speed: f64, gradient: f64) -> f64 {
        self.service_deceleration(speed) + gradient_deceleration(gradient)
    }

    /// \[s\] the build up time of the emergency brake T_be, for a target at a stop or not.
    pub fn emergency_build_up(&self, to_stop: bool) -> f64 {
        let position = BrakePosition::of(self.train.category);
        let basic = position.basic_emergency_build_up(self.train.length);
        values::KT_INT * if to_stop { basic } else { position.kto() * basic }
    }

    /// \[s\] the build up time of the service brake T_bs, for a target at a stop or not.
    pub fn service_build_up(&self, to_stop: bool) -> f64 {
        let position = BrakePosition::of(self.train.category);
        let basic = position.basic_service_build_up(self.train.length);
        if to_stop { basic } else { position.kto() * basic }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CurvePoint {
    location: f64,
    speed: f64,
}

/// A braking curve: the speed against the place, worked out back from its foot, where it reaches its lowest speed.
#[derive(Clone, Debug, PartialEq)]
pub struct BrakingCurve {
    /// From the foot back, the speed growing.
    points: Vec<CurvePoint>,
    foot: f64,
    foot_speed: f64,
}

impl BrakingCurve {
    /// The curve of the safe (EBD) or the expected (SBD) deceleration, at `foot_speed` at `foot`, up to `top_speed`; the
    /// gradient at a place the lowest under a train of the length of the model with its head there.
    pub fn build(
        model: &BrakeModel,
        gradients: &[GradientStep],
        foot: f64,
        foot_speed: f64,
        safe: bool,
        top_speed: f64,
    ) -> Self {
        let mut location = foot;
        let mut speed = foot_speed;
        let mut points = vec![CurvePoint { location, speed }];
        // from the foot back, a step of the speed at a time: the deceleration of the middle of the step, of the lowest gradient
        // under the train with its head there
        while speed < top_speed && points.len() < MOST_POINTS {
            let next = speed + SPEED_STEP;
            let middle = speed + 0.5 * SPEED_STEP;
            let gradient = lowest_gradient(gradients, location - model.train.length, location);
            let deceleration = if safe {
                model.safe_deceleration(middle, gradient)
            } else {
                model.expected_deceleration(middle, gradient)
            }
            .max(LEAST_DECELERATION);
            location -= (metres(next) * metres(next) - metres(speed) * metres(speed)) / (2.0 * deceleration);
            speed = next;
            points.push(CurvePoint { location, speed });
        }
        Self {
            points,
            foot,
            foot_speed,
        }
    }

    /// \[km/h\] of the curve at the place: the foot speed at the foot and past it.
    pub fn speed_at(&self, location: f64) -> f64 {
        let Some(last) = self.points.last() else {
            return self.foot_speed;
        };
        if location >= self.foot {
            return self.foot_speed;
        }
        if location <= last.location {
            return last.speed;
        }
        // the places fall along the points: the first point at or before the place. a place that is not a number is past none
        // of the points
        let after = self.points.partition_point(|point| point.location > location);
        let (Some(before), Some(after)) = (
            after.checked_sub(1).and_then(|i| self.points.get(i)),
            self.points.get(after),
        ) else {
            return self.foot_speed;
        };
        let share = (before.location - location) / (before.location - after.location).max(1e-9);
        lerp(before.speed, after.speed, share)
    }

    /// The place where the curve has the speed, the foot for a speed at or below the foot speed.
    pub fn location_of(&self, speed: f64) -> f64 {
        let Some(last) = self.points.last() else {
            return self.foot;
        };
        if speed <= self.foot_speed {
            return self.foot;
        }
        if speed >= last.speed {
            return last.location;
        }
        let after = self.points.partition_point(|point| point.speed < speed);
        let (Some(before), Some(after)) = (
            after.checked_sub(1).and_then(|i| self.points.get(i)),
            self.points.get(after),
        ) else {
            return self.foot;
        };
        let share = (speed - before.speed) / (after.speed - before.speed).max(1e-9);
        lerp(before.location, after.location, share)
    }

    /// \[m\] where it reaches its lowest speed.
    pub fn foot(&self) -> f64 {
        self.foot
    }

    /// \[km/h\] its lowest speed.
    pub fn foot_speed(&self) -> f64 {
        self.foot_speed
    }
}

/// What a target ahead is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetKind {
    /// A lower speed of the most restrictive speed profile, supervised by the emergency brake.
    SpeedDecrease,
    /// The end of the movement authority, supervised by the service brake.
    EndOfAuthority,
    /// The danger point beyond the end, supervised by the emergency brake.
    SupervisedLocation,
}

/// What is supervised ahead of the train.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    /// What is at the place, which says the brake it is supervised by.
    pub kind: TargetKind,
    /// \[m\] on the odometer.
    pub location: f64,
    /// \[km/h\] to be reached there.
    pub speed: f64,
    /// An end of the movement authority, near which the release speed takes over; not one of a level crossing.
    pub release: bool,
}

/// Where the train is and what it knows ahead, for a step of the supervision.
#[derive(Clone, Copy, Debug, Default)]
pub struct SupervisionInput<'a> {
    /// \[m\] the head of the train on the odometer.
    pub front: f64,
    /// \[km/h\]
    pub speed: f64,
    /// \[m/s2\]
    pub acceleration: f64,
    /// The most restrictive speed profile, from the head on, the first step in force at it.
    pub profile: &'a [SpeedStep],
    /// \[km/h\] near the end of the authority, 0 for none.
    pub release_speed: f64,
}

/// The kind of the speed and distance monitoring (3.13.10.1.2), in the order of the numbers of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Monitoring {
    /// CSM.
    #[default]
    Ceiling,
    /// TSM: braking to a target.
    Target,
    /// RSM: the release speed near the end of the authority.
    Release,
}

/// How the train runs against the supervised speeds, from the calmest on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SupervisionStatus {
    /// Below the indication: grey.
    #[default]
    Normal,
    /// The target is near: yellow.
    Indication,
    /// Above the permitted speed: orange.
    Overspeed,
    /// Above the warning speed: orange, the alarm sounds.
    Warning,
    /// The brakes are applied: red.
    Intervention,
}

/// The outcome of a step of the supervision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Supervision {
    /// How the speed stands to the limits.
    pub status: SupervisionStatus,
    /// Which monitoring runs.
    pub monitoring: Monitoring,
    /// Braking to a target, not the ceiling speed: TSM or RSM.
    pub target_monitoring: bool,
    /// The service brake intervention limit passed.
    pub service_brake: bool,
    /// The emergency brake intervention limit passed.
    pub emergency_brake: bool,
    /// The warning limit passed: the alarm sounds.
    pub warning: bool,
    /// \[km/h\] at the head.
    pub permitted: f64,
    /// \[km/h\]
    pub warning_speed: f64,
    /// \[km/h\]
    pub sbi: f64,
    /// \[km/h\]
    pub ebi: f64,
    /// \[km/h\] of the most restrictive target, the one shown.
    pub target_speed: f64,
    /// \[m\] on the odometer, of the target shown.
    pub target_location: f64,
    /// \[m\] to the target shown.
    pub target_distance: Option<f64>,
    /// \[km/h\] of the end of the authority, shown in the target and the release speed monitoring.
    pub release_speed: f64,
    /// \[m\] to the indication of the shown target, below 0 past it.
    pub indication_distance: Option<f64>,
    /// \[s\] at the present speed to that indication, in the ceiling speed monitoring under T_dispTTI.
    pub time_to_indication: Option<f64>,
}

/// The supervision status after the last one, by the transitions of 3.13.10.3.4, 3.13.10.4 and 3.13.10.5.5: the warning
/// lasts till the speed is back at the permitted one, the intervention as long as a brake is commanded. `now`: the status the
/// limits give at the moment.
pub fn next_status(
    previous: SupervisionStatus,
    now: &Supervision,
    speed: f64,
    brake_commanded: bool,
) -> SupervisionStatus {
    use SupervisionStatus::*;
    if now.service_brake || now.emergency_brake || (previous == Intervention && brake_commanded) {
        return Intervention;
    }
    // the release speed monitoring knows the indication and the intervention only
    if now.monitoring == Monitoring::Release {
        return Indication;
    }
    let above = speed > now.permitted;
    if speed > now.warning_speed || (above && previous == Warning) {
        Warning
    } else if above {
        Overspeed
    } else if now.monitoring == Monitoring::Ceiling {
        Normal
    } else {
        Indication
    }
}

#[derive(Clone, Debug, PartialEq)]
struct TargetCurve {
    target: Target,
    curve: BrakingCurve,
}

#[derive(Clone, Copy, Debug, Default)]
struct Limits {
    /// \[m\] locations of the limits for the present speed.
    ebi: f64,
    sbi: f64,
    indication: f64,
    /// \[km/h\] at the head.
    permitted_speed: f64,
    warning_speed: f64,
    sbi_speed: f64,
    ebi_speed: f64,
}

/// The curves the targets need, made once while the targets and the model don't change.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Supervisor {
    model: BrakeModel,
    curves: Vec<TargetCurve>,
}

impl Supervisor {
    /// The targets, the gradients or the model changed: the curves are made again.
    pub fn prepare(&mut self, model: BrakeModel, targets: &[Target], gradients: &[GradientStep]) {
        let top = model.train.max_speed.max(100.0) + 60.0;
        self.curves = targets
            .iter()
            .map(|&target| {
                let (foot_speed, safe) = match target.kind {
                    TargetKind::EndOfAuthority => (0.0, false),
                    TargetKind::SupervisedLocation => (0.0, true),
                    // it crosses the ceiling emergency brake limit of the lower speed at the place of the decrease (3.13.8.3.1)
                    TargetKind::SpeedDecrease => (target.speed + ebi_margin(target.speed), true),
                };
                TargetCurve {
                    target,
                    curve: BrakingCurve::build(&model, gradients, target.location, foot_speed, safe, top),
                }
            })
            .collect();
        self.model = model;
    }

    fn limits_of(&self, of: &TargetCurve, front: f64, speed_kmh: f64, acceleration: f64) -> Limits {
        let to_stop = of.target.speed <= 0.0;
        let speed = metres(speed_kmh);
        let target = metres(of.target.speed);
        let service_build_up = self.model.service_build_up(to_stop);
        let indication_time = (0.8 * service_build_up).max(5.0) + values::T_DRIVER;
        let curve = &of.curve;
        if of.target.kind == TargetKind::EndOfAuthority {
            // from the curve of the service brake (3.13.9.3.3.1)
            let sbi = curve.location_of(speed_kmh) - speed * service_build_up;
            let permitted = sbi - speed * values::T_DRIVER;
            return Limits {
                ebi: f64::MAX,
                sbi,
                indication: permitted - speed * indication_time,
                sbi_speed: curve.speed_at(front + speed * service_build_up),
                warning_speed: curve.speed_at(front + speed * (values::T_WARNING + service_build_up)),
                permitted_speed: curve.speed_at(front + speed * (values::T_DRIVER + service_build_up)),
                ebi_speed: f64::MAX,
            };
        }
        // from the curve of the emergency brake, with the speed the train still gains before the brake acts (3.13.9.3.2)
        let emergency_build_up = self.model.emergency_build_up(to_stop);
        let traction = (self.model.traction_cut_off - (values::T_WARNING + service_build_up)).max(0.0);
        let remaining = (emergency_build_up - traction).max(0.0);
        let gain1 = acceleration.clamp(0.0, 0.4) * traction;
        let gain2 = acceleration.clamp(0.0, 0.4) * remaining;
        let compensated = (speed + gain1).max(target) + gain2;
        let run = (speed + 0.5 * gain1).max(target) * traction
            + ((speed + gain1).max(target) + 0.5 * gain2) * remaining;
        let ebi = curve.location_of(kmh(compensated)) - run;
        let sbi = ebi - speed * service_build_up;
        let permitted = sbi - speed * values::T_DRIVER;
        // the speeds at the head, for the display and the comparison with the speed of the train (3.13.9.3.3.8, 3.13.9.3.5.7)
        let display = (speed + 0.5 * gain1) * traction + (speed + gain1 + 0.5 * gain2) * remaining;
        let gained = kmh(gain1 + gain2);
        let speed_at = |ahead: f64, floor: f64| (curve.speed_at(front + ahead + display) - gained).max(floor);
        // over the target speed the limits of the ceiling supervision of the lower speed (3.13.9.2)
        let target_speed = of.target.speed;
        let floor_of = |margin: f64| if to_stop { 0.0 } else { target_speed + margin };
        Limits {
            ebi,
            sbi,
            indication: permitted - speed * indication_time,
            ebi_speed: speed_at(0.0, floor_of(ebi_margin(target_speed))),
            sbi_speed: speed_at(speed * service_build_up, floor_of(sbi_margin(target_speed))),
            warning_speed: speed_at(
                speed * (service_build_up + values::T_WARNING),
                floor_of(warning_margin(target_speed)),
            ),
            permitted_speed: speed_at(speed * (service_build_up + values::T_DRIVER), target_speed),
        }
    }

    /// \[m\] where the release speed monitoring starts: the most restrictive SBI of the end of the authority and of the
    /// supervised location for the release speed, the train not accelerating (3.13.9.4.6).
    fn release_start(&self, release: f64) -> f64 {
        self.curves
            .iter()
            .filter(|curve| curve.target.release)
            .map(|curve| self.limits_of(curve, 0.0, release, 0.0).sbi)
            .fold(f64::MAX, f64::min)
    }

    /// \[km/h\] the release speed worked out on board (3.13.9.4.8): the highest the EBI of the supervised location allows at
    /// the end of the authority; 0 without an end of the authority and a supervised location beyond it.
    pub fn release_speed(&self) -> f64 {
        let of = |kind| {
            self.curves
                .iter()
                .find(|curve| curve.target.kind == kind && curve.target.release)
        };
        let (Some(end), Some(supervised)) =
            (of(TargetKind::EndOfAuthority), of(TargetKind::SupervisedLocation))
        else {
            return 0.0;
        };
        if supervised.target.location <= end.target.location {
            return 0.0;
        }
        // the highest speed whose EBI of the supervised location lies at the end of the authority or beyond, by halving
        let mut low = 0.0;
        let mut high = 200.0;
        for _ in 0..40 {
            let speed = 0.5 * (low + high);
            if self.limits_of(supervised, 0.0, speed, 0.0).ebi >= end.target.location {
                low = speed;
            } else {
                high = speed;
            }
        }
        low.floor()
    }

    /// The limits of the speed of the train at its place, and how it runs against them.
    pub fn supervise(&self, input: &SupervisionInput) -> Supervision {
        let ceiling = input.profile.first().map_or(0.0, |step| step.speed);
        // the ceiling supervision limits over the permitted speed (3.13.9.2, table 5)
        let mut result = Supervision {
            permitted: ceiling,
            warning_speed: ceiling + warning_margin(ceiling),
            sbi: ceiling + sbi_margin(ceiling),
            ebi: ceiling + ebi_margin(ceiling),
            ..Supervision::default()
        };
        let release = input.release_speed;
        let in_release = release > 0.0 && input.front >= self.release_start(release);
        let mut shown = f64::MAX;
        for curve in &self.curves {
            let target = &curve.target;
            if target.location < input.front && target.kind == TargetKind::SpeedDecrease {
                continue;
            }
            let limits = self.limits_of(curve, input.front, input.speed, input.acceleration);
            if target.release && in_release {
                // in the release speed monitoring the permitted speed is the release speed (3.13.9.4), which near the end is its
                // EBI, with no SBI, warning or permitted speed of its own (3.13.9.4.1)
                result.permitted = result.permitted.min(release);
                result.ebi = result.ebi.min(release);
            } else {
                result.permitted = result.permitted.min(limits.permitted_speed);
                result.warning_speed = result.warning_speed.min(limits.warning_speed);
                result.sbi = result.sbi.min(limits.sbi_speed);
                result.ebi = result.ebi.min(limits.ebi_speed);
            }
            // the target shown is the one which allows the least now, the nearer one of two the same
            if target.speed >= ceiling || limits.permitted_speed >= shown {
                continue;
            }
            shown = limits.permitted_speed;
            result.target_speed = target.speed;
            result.target_location = target.location;
            result.target_distance = Some((target.location - input.front).max(0.0));
            result.indication_distance = Some(limits.indication - input.front);
            result.target_monitoring = input.front >= limits.indication;
        }
        if in_release {
            result.monitoring = Monitoring::Release;
        } else if result.target_monitoring {
            result.monitoring = Monitoring::Target;
        }
        result.target_monitoring = result.monitoring != Monitoring::Ceiling;
        if result.target_monitoring {
            result.release_speed = release;
        }
        // the time to the indication at the present speed, of a target below it: one slower the train never reaches
        // (3.13.10.3.10)
        if result.monitoring == Monitoring::Ceiling && result.target_speed < input.speed {
            result.time_to_indication = result
                .indication_distance
                .filter(|distance| *distance > 0.0)
                .map(|distance| distance / metres(input.speed))
                .filter(|time| *time < values::DISP_TTI);
        }
        result.emergency_brake = input.speed > result.ebi;
        result.service_brake = input.speed > result.sbi;
        result.warning = !in_release && input.speed > result.warning_speed;
        result.status = next_status(SupervisionStatus::Normal, &result, input.speed, false);
        result
    }
}
