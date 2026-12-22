// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/gamepadinput.cpp (process_axes)
//! Turning the raw reading of a stick, a lever or a pedal into a number commands can use.

use crate::action::{Action, PlayerAction};
use crate::command::Command;

/// Which parameter of an action an axis gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Param {
    /// Sideways, or the only parameter there is.
    #[default]
    First,
    /// Forward or up.
    Second,
}

impl Param {
    pub(crate) fn index(self) -> usize {
        usize::from(self == Param::Second)
    }
}

/// The readings an axis gives at its ends and at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    /// The lowest reading.
    pub min: f64,
    /// The reading at rest. A pedal or a trigger rests at an end, so this equals `min` or `max` there.
    pub center: f64,
    /// The highest reading.
    pub max: f64,
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            min: -1.0,
            center: 0.0,
            max: 1.0,
        }
    }
}

impl Calibration {
    /// An axis which rests at its lower end, as a trigger does.
    pub const TRIGGER: Self = Self {
        min: -1.0,
        center: -1.0,
        max: 1.0,
    };

    /// Whether the axis moves to one side only.
    pub fn is_one_sided(&self) -> bool {
        self.min == self.center || self.center == self.max
    }

    /// Whether the numbers make sense: finite, in order, and not all the same.
    pub fn is_valid(&self) -> bool {
        let finite = [self.min, self.center, self.max].iter().all(|v| v.is_finite());
        finite && self.min <= self.center && self.center <= self.max && self.min < self.max
    }

    /// The reading as -1 to 1 with rest at 0. An axis resting at its upper end gives 0 to -1.
    fn normalize(&self, raw: f64) -> f64 {
        let (travel, sign) = if raw >= self.center {
            (self.max - self.center, 1.0)
        } else {
            (self.center - self.min, -1.0)
        };
        if travel <= 0.0 {
            return 0.0;
        }
        sign * ((raw - self.center).abs() / travel).min(1.0)
    }
}

/// How the deflection of an axis translates into its effect. Works on the size of the deflection, 0 to 1, the same way for
/// both sides.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Curve {
    #[default]
    /// The effect equals the deflection.
    Linear,
    /// The deflection to this power. More than 1 is finer around the rest.
    Power(f64),
    /// Straight lines between points `[deflection, effect]` in rising order of deflection.
    Points(Vec<[f64; 2]>),
    /// `p0 + p1 x + p2 x^2 + …`, the kind of curve MaSzyna calibrates consoles with.
    Polynomial([f64; 6]),
}

impl Curve {
    /// Why the curve can't be used, if it can't.
    pub fn fault(&self) -> Option<&'static str> {
        match self {
            Curve::Linear => None,
            Curve::Power(power) => (!(0.05..=20.0).contains(power)).then_some("a power between 0.05 and 20"),
            Curve::Points(points) => {
                let numbers = points.iter().flatten().all(|v| (0.0..=1.0).contains(v));
                let rising = points.windows(2).all(|w| matches!(w, [a, b] if a[0] < b[0]));
                let fine = numbers && rising && (2..=64).contains(&points.len());
                (!fine).then_some("2 to 64 points between 0 and 1, the first numbers rising")
            }
            Curve::Polynomial(p) => p.iter().any(|v| !v.is_finite()).then_some("6 numbers"),
        }
    }

    /// The effect of a deflection, both 0 to 1.
    pub fn apply(&self, x: f64) -> f64 {
        let y = match self {
            Curve::Linear => x,
            Curve::Power(power) => x.powf(*power),
            Curve::Points(points) => interpolate(points, x),
            Curve::Polynomial(p) => p.iter().rev().fold(0.0, |sum, factor| sum * x + factor),
        };
        if y.is_finite() { y.clamp(0.0, 1.0) } else { 0.0 }
    }
}

fn interpolate(points: &[[f64; 2]], x: f64) -> f64 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return x;
    };
    if x <= first[0] {
        return first[1];
    }
    for pair in points.windows(2) {
        if let [a, b] = pair
            && x <= b[0]
        {
            return a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]);
        }
    }
    last[1]
}

/// The dead zone of the C++.
pub const DEFAULT_DEAD_ZONE: f64 = 0.15;

/// Everything the player can set about one axis.
#[derive(Clone, Debug, PartialEq)]
pub struct AxisSettings {
    /// How the device reports the axis.
    pub calibration: Calibration,
    /// Turns the axis around.
    pub inverted: bool,
    /// Deflections below this count as rest, 0 to 1.
    pub dead_zone: f64,
    /// Deflections above this count as full, 0 to 1.
    pub saturation: f64,
    /// The shape between the dead zone and the saturation.
    pub curve: Curve,
}

impl Default for AxisSettings {
    fn default() -> Self {
        Self {
            calibration: Calibration::default(),
            inverted: false,
            dead_zone: DEFAULT_DEAD_ZONE,
            saturation: 1.0,
            curve: Curve::Linear,
        }
    }
}

impl AxisSettings {
    /// The deflection for a raw reading: -1 to 1, 0 at rest.
    pub fn apply(&self, raw: f64) -> f64 {
        if !raw.is_finite() {
            return 0.0;
        }
        let value = self.calibration.normalize(raw);
        let size = value.abs();
        if size <= self.dead_zone {
            return 0.0;
        }
        let range = (self.saturation - self.dead_zone).max(1e-6);
        let shaped = self.curve.apply(((size - self.dead_zone) / range).min(1.0));
        if (value < 0.0) != self.inverted {
            -shaped
        } else {
            shaped
        }
    }
}

/// Finds the ends and the rest of an axis while the player moves it: begin with the axis at rest, then move it to both ends.
#[derive(Clone, Copy, Debug)]
pub struct CalibrationRecorder {
    calibration: Calibration,
}

impl CalibrationRecorder {
    /// Starts with the reading at rest.
    pub fn new(rest: f64) -> Self {
        let rest = if rest.is_finite() { rest } else { 0.0 };
        Self {
            calibration: Calibration {
                min: rest,
                center: rest,
                max: rest,
            },
        }
    }

    /// Takes in a reading.
    pub fn record(&mut self, raw: f64) {
        if raw.is_finite() {
            self.calibration.min = self.calibration.min.min(raw);
            self.calibration.max = self.calibration.max.max(raw);
        }
    }

    /// The result, once the axis moved far enough to tell. A side which hardly moved is taken for the end the axis rests at.
    pub fn finish(&self) -> Option<Calibration> {
        let Calibration { min, center, max } = self.calibration;
        let travel = max - min;
        if travel < 0.1 {
            return None;
        }
        let snap = travel * 0.05;
        Some(Calibration {
            min: if center - min < snap { center } else { min },
            center,
            max: if max - center < snap { center } else { max },
        })
    }
}

/// What numbers an action takes from an axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scale {
    /// -1 to 1, sent for as long as it isn't 0.
    Movement,
    /// A distance to turn, sent for as long as it isn't 0.
    Turn,
    /// 0 to 1, sent when it changes.
    Fraction,
    /// The number of a position of the master controller.
    MasterPosition,
    /// The number of a position of the second controller.
    SecondPosition,
}

impl Scale {
    pub(crate) fn of(action: Action) -> Self {
        use Command as C;
        match action {
            Action::Command(C::ViewTurn) | Action::Player(PlayerAction::Look) => Scale::Turn,
            Action::Command(
                C::MoveHorizontal | C::MoveHorizontalFast | C::MoveVertical | C::MoveVerticalFast,
            )
            | Action::Player(PlayerAction::Walk) => Scale::Movement,
            Action::Command(C::MasterControllerSet) => Scale::MasterPosition,
            Action::Command(C::SecondControllerSet) => Scale::SecondPosition,
            _ => Scale::Fraction,
        }
    }

    /// Whether 0 means to stop, so that it has to be sent once at the end.
    pub(crate) fn is_centered(self) -> bool {
        matches!(self, Scale::Movement | Scale::Turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_dead_zone_starts_from_zero() {
        let axis = AxisSettings::default();
        assert_eq!(axis.apply(0.15), 0.0);
        assert_eq!(axis.apply(-0.1), 0.0);
        assert!(close(axis.apply(0.575), 0.5));
        assert!(close(axis.apply(-0.575), -0.5));
        assert_eq!(axis.apply(1.0), 1.0);
        assert_eq!(axis.apply(-7.0), -1.0);
        assert_eq!(axis.apply(f64::NAN), 0.0);
    }

    #[test]
    fn a_trigger_gives_one_side() {
        let axis = AxisSettings {
            calibration: Calibration::TRIGGER,
            dead_zone: 0.0,
            ..AxisSettings::default()
        };
        assert_eq!(axis.apply(-1.0), 0.0);
        assert_eq!(axis.apply(0.0), 0.5);
        assert_eq!(axis.apply(1.0), 1.0);
        let upside_down = AxisSettings {
            calibration: Calibration {
                min: 0.0,
                center: 100.0,
                max: 100.0,
            },
            inverted: true,
            ..axis
        };
        assert_eq!(upside_down.apply(100.0), 0.0);
        assert_eq!(upside_down.apply(25.0), 0.75);
    }

    #[test]
    fn curves_bend_both_sides_alike() {
        let mut axis = AxisSettings {
            dead_zone: 0.0,
            curve: Curve::Power(2.0),
            ..AxisSettings::default()
        };
        assert_eq!(axis.apply(0.5), 0.25);
        assert_eq!(axis.apply(-0.5), -0.25);
        axis.curve = Curve::Points(vec![[0.0, 0.0], [0.5, 0.1], [1.0, 1.0]]);
        assert!(close(axis.apply(0.75), 0.55));
        axis.curve = Curve::Polynomial([0.0, 0.5, 0.5, 0.0, 0.0, 0.0]);
        assert!(close(axis.apply(0.5), 0.375));
        axis.curve = Curve::Linear;
        axis.saturation = 0.8;
        assert_eq!(axis.apply(0.9), 1.0);
    }

    #[test]
    fn useless_curves_are_found() {
        assert_eq!(Curve::Power(1.5).fault(), None);
        assert!(Curve::Power(f64::NAN).fault().is_some());
        assert!(Curve::Points(vec![[0.5, 0.0], [0.5, 1.0]]).fault().is_some());
        assert!(Curve::Points(vec![]).fault().is_some());
        assert!(Curve::Polynomial([f64::INFINITY; 6]).fault().is_some());
    }

    #[test]
    fn calibration_is_recorded_from_movement() {
        let mut stick = CalibrationRecorder::new(0.03);
        assert_eq!(stick.finish(), None);
        for raw in [0.2, 0.93, 0.0, -0.96, f64::NAN] {
            stick.record(raw);
        }
        let expected = Calibration {
            min: -0.96,
            center: 0.03,
            max: 0.93,
        };
        assert_eq!(stick.finish(), Some(expected));
        let mut pedal = CalibrationRecorder::new(-0.99);
        pedal.record(-1.0);
        pedal.record(0.98);
        let found = pedal.finish().unwrap();
        assert!(found.is_one_sided() && found.is_valid(), "{found:?}");
    }
}
