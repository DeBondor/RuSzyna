// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/groupedmotors/seriesmotorgroups.cpp
//! The balance of the voltages of groups of motors on a generator: what current each takes.

use rsz_core::math;
use rsz_dynamics::series_motor::{BRUSH_CURRENT, SeriesMotor};

use super::groups::{LEAST_CURRENT, MAX_GROUPS, MOST_CURRENT, VoltageSource};
use crate::traction::num::{clamp, max};

const ITERATIONS: usize = 40;
/// Of the balance of a group \[V\].
const CURRENT_TOLERANCE: f64 = 1e-6;
/// Of the balance of the generator \[V\].
const VOLTAGE_TOLERANCE: f64 = 1e-6;

/// Newton's steps between two bounds, a bisection where one would leave them.
fn next_guess(newton: f64, low: f64, high: f64) -> f64 {
    if newton <= low || newton >= high {
        0.5 * (low + high)
    } else {
        newton
    }
}

/// The balance of a group of motors in series at a step: the same current through them all.
#[derive(Clone, Copy)]
pub(super) struct GroupBalance<'a> {
    pub motor: &'a SeriesMotor,
    pub field_share: f64,
    /// The inductance of the group over the step \[ohm\].
    pub inductance_rate: f64,
    /// The current before the step \[A\].
    pub previous: f64,
    /// Of the circuits of its motors together \[ohm\].
    pub resistance: f64,
    /// The angular speeds of its motors together \[rad/s\].
    pub omega: f64,
    pub motors: f64,
    pub closed: bool,
    /// The current found \[A\].
    pub current: f64,
}

impl GroupBalance<'_> {
    /// The voltage the group takes at the current \[V\].
    fn voltage(&self, current: f64) -> f64 {
        self.inductance_rate * (current - self.previous)
            + self.motor.flux(current, self.field_share) * self.omega
            + self.resistance * current
            + self.motors * self.motor.brush_drop(current)
    }

    /// Its slope by the current \[ohm\].
    fn slope(&self, current: f64) -> f64 {
        let cosh = math::cosh(current / BRUSH_CURRENT);
        self.inductance_rate
            + self.motor.flux_slope_at(current, self.field_share) * self.omega
            + self.resistance
            + self.motors * self.motor.brush_drop / BRUSH_CURRENT / (cosh * cosh)
    }

    /// The current the group takes at the voltage \[A\], looked for from `start`.
    fn current_at(&self, target: f64, start: f64) -> f64 {
        if self.voltage(LEAST_CURRENT) >= target {
            return LEAST_CURRENT;
        }
        let (mut low, mut high) = (LEAST_CURRENT, MOST_CURRENT);
        let mut x = clamp(start, low, high);
        for _ in 0..ITERATIONS {
            let error = self.voltage(x) - target;
            if error.abs() < CURRENT_TOLERANCE {
                return x;
            }
            if error > 0.0 {
                high = x;
            } else {
                low = x;
            }
            let gradient = self.slope(x);
            let newton = if gradient > 0.0 { x - error / gradient } else { low };
            x = next_guess(newton, low, high);
        }
        x
    }
}

/// The groups on the generator at a step.
pub(super) struct CircuitBalance<'a> {
    pub groups: [Option<GroupBalance<'a>>; MAX_GROUPS],
    pub source: &'a dyn VoltageSource,
}

impl CircuitBalance<'_> {
    pub fn closed_count(&self) -> usize {
        self.groups.iter().flatten().filter(|group| group.closed).count()
    }

    /// The groups take the voltage given; the sum of their currents \[A\] and its slope by the voltage \[1/ohm\].
    fn take(&mut self, voltage: f64) -> (f64, f64) {
        let (mut sum, mut conductance) = (0.0, 0.0);
        for group in self.groups.iter_mut().flatten() {
            if !group.closed {
                group.current = 0.0;
                continue;
            }
            group.current = group.current_at(voltage, group.current);
            sum += group.current;
            if group.current > LEAST_CURRENT {
                conductance += 1.0 / max(group.slope(group.current), 1e-9);
            }
        }
        (sum, conductance)
    }

    /// The voltage at which the generator gives what the groups take \[V\], looked for from `start`.
    pub fn solve(&mut self, start: f64) -> f64 {
        let carried = self.closed_count() as f64;
        let mut low = self.source.voltage(MOST_CURRENT * carried);
        let mut high = self.source.voltage(LEAST_CURRENT * carried);
        let mut x = clamp(start, low, high);
        for _ in 0..ITERATIONS {
            let (sum, conductance) = self.take(x);
            let error = x - self.source.voltage(sum);
            if error.abs() < VOLTAGE_TOLERANCE {
                return x;
            }
            if error > 0.0 {
                high = x;
            } else {
                low = x;
            }
            // the generator's voltage falls with the current, the groups' currents rise with the voltage
            let gradient = 1.0 - self.source.slope(sum) * conductance;
            x = next_guess(x - error / gradient, low, high);
        }
        self.take(x);
        x
    }
}

/// A group with its fields ahead of its armatures.
#[derive(Clone, Copy, Default)]
pub(super) struct FieldsAheadGroup {
    pub closed: bool,
    /// Of the current of the group its fields keep.
    pub field_share: f64,
    /// Of its fields with their shunt, and its cables \[ohm\].
    pub field_resistance: f64,
    /// Of its armatures \[ohm\].
    pub armature_resistance: f64,
    /// The angular speeds of its motors together \[rad/s\].
    pub omega: f64,
    /// \[A\]
    pub current: f64,
}

const SWEEPS: usize = 40;
const BISECTIONS: usize = 45;
/// \[A\]
const MOST_BRIDGE_CURRENT: f64 = 4000.0;
/// The change of the currents in a sweep under which they are settled \[A\].
const SETTLED: f64 = 0.02;

/// The two groups with their fields ahead of their armatures and a bridge between them, at a step: the voltage of the
/// generator falls on the fields of a group (shunted or not) and its cables, then on its armatures; the bridge takes a
/// current from between the fields and the armatures of the first group to those of the second. The circuit is taken at its
/// balance, its time (some 40 ms) being short of a step of the simulation, and no group takes a current back.
pub(super) struct FieldsAheadBalance<'a> {
    pub motor: &'a SeriesMotor,
    pub source: &'a dyn VoltageSource,
    pub in_series: f64,
    /// 0, no bridge \[ohm\].
    pub bridge_resistance: f64,
    pub groups: [FieldsAheadGroup; 2],
    /// The current of the bridge, from the first group to the second \[A\].
    pub bridge: f64,
}

impl FieldsAheadBalance<'_> {
    /// The current of the armatures of a group with that of its fields and of the bridge given \[A\].
    pub fn armature_current(&self, group: usize, current: f64, bridge: f64) -> f64 {
        if group == 0 {
            current - bridge
        } else {
            current + bridge
        }
    }

    /// The voltage on the armatures of a group \[V\].
    fn armature_voltage(&self, group: usize, current: f64, bridge: f64) -> f64 {
        let armature = self.armature_current(group, current, bridge);
        let group = &self.groups[group];
        self.motor.field_flux(group.field_share * current) * group.omega
            + armature * group.armature_resistance
            + self.in_series * self.motor.brush_drop(armature)
    }

    /// What the generator gives over what a group takes at its current \[V\], the other group and the bridge as they are.
    fn surplus(&self, group: usize, current: f64) -> f64 {
        let voltage = self.source.voltage(current + self.groups[1 - group].current);
        voltage
            - current * self.groups[group].field_resistance
            - self.armature_voltage(group, current, self.bridge)
    }

    fn solve_group(&self, group: usize) -> f64 {
        if !self.groups[group].closed || self.surplus(group, 0.0) <= 0.0 {
            return 0.0;
        }
        bisect(0.0, MOST_CURRENT, |current| self.surplus(group, current) > 0.0)
    }

    fn solve_bridge(&self) -> f64 {
        let [first, second] = &self.groups;
        bisect(-MOST_BRIDGE_CURRENT, MOST_BRIDGE_CURRENT, |bridge| {
            let drive = self.armature_voltage(0, first.current, bridge)
                - self.armature_voltage(1, second.current, bridge)
                - self.bridge_resistance * bridge;
            drive > 0.0
        })
    }

    pub fn solve(&mut self) {
        for _ in 0..SWEEPS {
            let mut change = 0.0;
            for group in 0..self.groups.len() {
                let was = self.groups[group].current;
                self.groups[group].current = self.solve_group(group);
                change += (self.groups[group].current - was).abs();
            }
            if self.bridge_resistance > 0.0 {
                let was = self.bridge;
                self.bridge = self.solve_bridge();
                change += (self.bridge - was).abs();
            }
            if change < SETTLED {
                return;
            }
        }
    }
}

/// The point between the bounds up to which `below` holds.
fn bisect(mut low: f64, mut high: f64, below: impl Fn(f64) -> bool) -> f64 {
    for _ in 0..BISECTIONS {
        let middle = 0.5 * (low + high);
        if below(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}
