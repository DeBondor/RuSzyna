// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sp32/rheostaticbrake.h
//! The rheostatic brake of the SP32 ("Obsluga i utrzymanie lokomotywy spalinowej serii SP32", vol. 1A, p. 101 and 139; MaSzyna
//! #1038): the contactors c9 and c10 put the armatures of each group of traction motors on a resistor of its own, the fields
//! of all the motors are joined in series and fed by the alternator through the contactor c8, so the motors work as separately
//! excited generators turned by the wheels.
//!
//! The position of the brake sets the current of the fields; a feedback from the resistors takes the fields down so that no
//! resistor carries more than `CurrentLimit`. The fans of the resistors run on the voltage of a part of them, so they go with
//! the current. The time relays d18 and d19 hold the change between driving and braking for `SwitchDelay` either way.

use rsz_dynamics::series_motor::SeriesMotor;
use rsz_vehicle_def::fiz;

use super::MAX_MOTORS;
use super::groups::{MAX_GROUPS, MotorGroupsState, motor_index};
use crate::numbers::{max, min};
use crate::types::state_macro::state;

/// The steps of the search for the current of the fields which leaves the resistors their limit.
const LIMIT_STEPS: u32 = 40;

state! {
    /// The rheostatic brake (`RheostaticBrake::State` and what it shows of its last step).
    pub struct RheostaticBrakeState {
        /// How long ago the brake was asked for, up to `SwitchDelay` \[s\].
        pub waited: f64,
        /// What is left of the time relay after the brake went off \[s\].
        pub release_left: f64,
        /// The contactors of the brake are closed: the motors brake.
        pub closed: bool,
        /// The current of the fields \[A\].
        pub field_current: f64,
        /// The current of the armatures of each group and of its resistor \[A\], with the sign of the turning.
        pub currents: [f64; MAX_GROUPS],
    }
}

/// What a step of the brake goes by.
pub(super) struct BrakeInputs<'a> {
    /// The effort asked for, 0 to 1.
    pub demand: f64,
    /// The engine running, the excitation not cut, all the groups in.
    pub allowed: bool,
    /// The angular speed of each motor \[rad/s\], in the direction it drives in.
    pub omega: &'a [f64; MAX_MOTORS],
    /// The step \[s\].
    pub dt: f64,
}

/// The motors the brake works with.
pub(super) struct Motors<'a> {
    pub config: &'a fiz::MotorGroups,
    pub state: &'a MotorGroupsState,
    pub motor: &'a SeriesMotor,
}

impl Motors<'_> {
    fn groups(&self) -> usize {
        usize::try_from(self.config.groups).unwrap_or(0).min(MAX_GROUPS)
    }

    /// The motors of a group by their wheelsets.
    fn of(&self, group: usize) -> impl Iterator<Item = usize> {
        let places = usize::try_from(self.config.in_series).unwrap_or(0);
        (0..places)
            .map(move |place| motor_index(self.config, group, place))
            .filter(|index| *index < MAX_MOTORS)
    }

    /// The temperature of the field of a motor \[degrees C\]: of its whole circuit, where they aren't ahead of the armatures.
    fn field_temperature(&self, motor: usize) -> f64 {
        if self.config.has_fields_ahead() {
            self.state.field_temperatures[motor]
        } else {
            self.state.temperatures[motor]
        }
    }

    /// The current of a group on its resistor \[A\] with the fields carrying the current given: the electromotive forces of its
    /// motors on the resistor and their armatures, less the drop of the brushes, which can't turn the current round.
    fn current(
        &self,
        brake: &fiz::RheostaticBrake,
        group: usize,
        field: f64,
        omega: &[f64; MAX_MOTORS],
    ) -> f64 {
        let flux = self.motor.field_flux(field);
        let mut force = 0.0;
        let mut resistance = brake.resistance;
        for index in self.of(group) {
            force += flux * omega[index];
            resistance += self.motor.armature_resistance(self.state.temperatures[index]);
        }
        let brushes = f64::from(self.config.in_series) * self.motor.brush_drop(force / resistance).abs();
        max(force.abs() - brushes, 0.0).copysign(force) / resistance
    }

    fn greatest_current(&self, brake: &fiz::RheostaticBrake, field: f64, omega: &[f64; MAX_MOTORS]) -> f64 {
        (0..self.groups()).fold(0.0, |greatest, group| {
            max(greatest, self.current(brake, group, field, omega).abs())
        })
    }

    /// The current of the fields the feedback leaves of the one asked for \[A\]: the greatest with which no resistor carries
    /// more than `CurrentLimit`, the currents of the resistors rising with that of the fields.
    fn limited_field(&self, brake: &fiz::RheostaticBrake, asked: f64, omega: &[f64; MAX_MOTORS]) -> f64 {
        if brake.current_limit <= 0.0 || self.greatest_current(brake, asked, omega) <= brake.current_limit {
            return asked;
        }
        let (mut low, mut high) = (0.0, asked);
        for _ in 0..LIMIT_STEPS {
            let middle = 0.5 * (low + high);
            if self.greatest_current(brake, middle, omega) > brake.current_limit {
                high = middle;
            } else {
                low = middle;
            }
        }
        low
    }
}

impl RheostaticBrakeState {
    /// The line contactors are held open: the brake is asked for or on, or the time relay still runs after it.
    pub fn holds_traction(&self) -> bool {
        self.closed || self.waited > 0.0 || self.release_left > 0.0
    }

    /// The greatest current of a resistor \[A\], whichever way it goes.
    pub fn greatest_current(&self) -> f64 {
        self.currents
            .iter()
            .fold(0.0, |greatest, current| max(greatest, current.abs()))
    }

    /// The power the resistors turn into heat \[W\].
    pub fn resistor_power(&self, config: &fiz::RheostaticBrake) -> f64 {
        self.currents.iter().fold(0.0, |power, current| {
            power + current * current * config.resistance
        })
    }

    /// The speed of the fans of the resistors, of their rated one: by the voltage of the resistor which carries the most.
    pub fn fan_speed(&self, config: &fiz::RheostaticBrake) -> f64 {
        if config.fan_voltage > 0.0 {
            self.greatest_current() * config.resistance / config.fan_voltage
        } else {
            0.0
        }
    }

    /// The voltage the alternator gives the fields in series \[V\].
    pub(super) fn field_voltage(&self, motors: &Motors<'_>) -> f64 {
        let resistance = (0..motors.config.motors().min(MAX_MOTORS)).fold(0.0, |sum, motor| {
            sum + motors.motor.field_resistance(motors.field_temperature(motor))
        });
        self.field_current * resistance
    }

    /// A step: the relays, the currents, and into `moments` that of each motor \[N m\] in the direction it drives in, which are
    /// left alone while the motors don't brake.
    pub(super) fn update(
        &mut self,
        config: &fiz::RheostaticBrake,
        input: &BrakeInputs<'_>,
        motors: &Motors<'_>,
        moments: &mut [f64; MAX_MOTORS],
    ) {
        self.currents = [0.0; MAX_GROUPS];
        self.field_current = 0.0;
        if !config.is_defined() || input.demand <= 0.0 || !input.allowed {
            // the contactors of the brake open: the line contactors wait for the time relay
            self.release_left = if self.closed {
                config.switch_delay
            } else {
                max(self.release_left - input.dt, 0.0)
            };
            self.closed = false;
            self.waited = 0.0;
            return;
        }
        self.waited = min(self.waited + input.dt, config.switch_delay);
        self.closed = self.waited >= config.switch_delay;
        if !self.closed {
            return;
        }
        let asked = min(input.demand, 1.0) * config.field_current;
        self.field_current = motors.limited_field(config, asked, input.omega);
        let flux = motors.motor.field_flux(self.field_current);
        for group in 0..motors.groups() {
            let current = motors.current(config, group, self.field_current, input.omega);
            self.currents[group] = current;
            for index in motors.of(group) {
                // against the turning: the moment of the armature's current in the field, and the losses of the motor
                moments[index] =
                    -flux * current - motors.motor.loss_moment(input.omega[index], current.abs(), 1.0);
            }
        }
    }
}
