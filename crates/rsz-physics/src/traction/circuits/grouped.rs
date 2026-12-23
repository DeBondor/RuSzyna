// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/groupedmotors/groupedcircuit.h, physics/components/groupedmotors/groupedcircuit.cpp, physics/components/groupedmotors/groupedmaincircuit.cpp
//! What the circuits with their motors in groups on the main generator have alike: the motors by their own curve, the power
//! the field regulator holds at each position (`LoadSchedule:`) and the emergency contactor (`EmergencyContactor:`), which
//! takes the excitation off and the engine to idling when a protection acts, until the controller is back at 0.

use rsz_vehicle_def::fiz;

use super::groups::{
    MAX_GROUPS, MotorGroupsInputs, MotorGroupsResult, MotorGroupsState, VoltageSource, motor_of,
};
use super::{CircuitInputs, EngineView, MAX_MOTORS};
use crate::traction::num::clamp;
use crate::types::TWO_PI;
use crate::types::state_macro::state;

/// How far over what the air burns the rack has to ask, of the full fuel, for the boost protection to count as acting.
const BOOST_MARGIN: f64 = 0.005;

state! {
    /// What takes the load off the engine (`GroupedCircuit::Protections`).
    #[derive(Copy)]
    pub struct IdleCauses {
        /// An overcurrent relay of a group.
        pub overcurrent: bool,
        /// The temperature of the water.
        pub water_temperature: bool,
        /// The temperature of the oil.
        pub oil_temperature: bool,
        /// The brake pipe emptied.
        pub pipe_pressure: bool,
        /// The vigilance device or the cab signal braking.
        pub security: bool,
    }

    /// The shared part of a circuit (`GroupedCircuit::SharedState`).
    pub struct GroupedState {
        /// The motors.
        pub groups: MotorGroupsState,
        /// What holds the engine without load: the emergency contactor is picked up, until the controller is back at 0.
        pub idle_causes: IdleCauses,
        /// The result of the last step.
        pub last: MotorGroupsResult,
        /// The power taken from the shaft of the engine \[W\].
        pub shaft_power: f64,
        /// The contactor of the excitation was closed in the last step.
        pub excited: bool,
        /// The engine only idles because the blowers of the motors stand.
        pub blowers_missing: bool,
    }
}

impl IdleCauses {
    /// Any of them.
    pub fn any(&self) -> bool {
        self.overcurrent
            || self.water_temperature
            || self.oil_temperature
            || self.pipe_pressure
            || self.security
    }

    /// These and those given.
    fn add(&mut self, other: &Self) {
        self.overcurrent |= other.overcurrent;
        self.water_temperature |= other.water_temperature;
        self.oil_temperature |= other.oil_temperature;
        self.pipe_pressure |= other.pipe_pressure;
        self.security |= other.security;
    }
}

/// What a step of such a circuit goes by (`GroupedCircuit::Inputs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupedInputs {
    /// Of the controller, 0 with no power asked for.
    pub position: i32,
    /// The line contactors closed.
    pub contactors: bool,
    /// \[1/s\]
    pub engine_revolutions: f64,
    /// The fill of the fuel rack of the engine, 0 to 1.
    pub rack: f64,
    /// The fill the engine is meant to run at on the position.
    pub rack_schedule: f64,
    /// The boost protection of the engine holds the fuel back.
    pub boost_limited: bool,
    /// The revolutions of the engine under those set, of its greatest ones.
    pub revolutions_shortfall: f64,
    /// \[rad/s\], in the direction the motors drive in.
    pub motor_omega: [f64; MAX_MOTORS],
    /// The groups the disconnector takes out.
    pub groups_out: [bool; MAX_GROUPS],
    /// The protections acting now, besides the overcurrent relays.
    pub idle_causes: IdleCauses,
    /// The excitation taken away by the vehicle's own protection, which holds it until the controller is back at 0 itself.
    pub excitation_cut: bool,
    /// The blowers of the motors run.
    pub blowers: bool,
    /// The stages of field shunting the relays may let in.
    pub stages: i32,
    /// \[degrees C\]
    pub ambient: f64,
    /// \[s\]
    pub dt: f64,
}

impl Default for GroupedInputs {
    fn default() -> Self {
        Self {
            position: 0,
            contactors: false,
            engine_revolutions: 0.0,
            rack: 0.0,
            rack_schedule: 0.0,
            boost_limited: false,
            revolutions_shortfall: 0.0,
            motor_omega: [0.0; MAX_MOTORS],
            groups_out: [false; MAX_GROUPS],
            idle_causes: IdleCauses::default(),
            excitation_cut: false,
            blowers: true,
            stages: 0,
            ambient: 20.0,
            dt: 0.0,
        }
    }
}

impl GroupedInputs {
    /// The inputs by those of the vehicle, without those of a field regulator holding the load of `LoadSchedule:`.
    pub(super) fn shared(config: &fiz::GroupedMotors, input: &CircuitInputs) -> Self {
        Self {
            position: input.position,
            contactors: input.contactors,
            engine_revolutions: input.engine_revolutions,
            motor_omega: input.motor_omega,
            groups_out: groups_out(&config.groups, input.powered_axles),
            idle_causes: idle_causes(&config.emergency, input),
            excitation_cut: input.excitation_cut,
            blowers: input.blowers,
            stages: input.stages,
            ambient: input.ambient,
            dt: input.dt,
            ..Self::default()
        }
    }

    /// The same with a field regulator which holds the power of the position given.
    pub(super) fn regulated(
        config: &fiz::GroupedMotors,
        input: &CircuitInputs,
        engine: &EngineView<'_>,
        scheduled_position: i32,
    ) -> Self {
        Self {
            rack: engine.governor.rack,
            rack_schedule: rack_schedule(
                engine,
                input.engine_revolutions,
                schedule(config, scheduled_position),
            ),
            boost_limited: boost_limited(engine, input.engine_revolutions),
            ..Self::shared(config, input)
        }
    }

    /// No group is taken out by the disconnector.
    pub(super) fn all_groups(&self) -> bool {
        !self.groups_out.contains(&true)
    }
}

/// The power of the shaft of the engine the regulator holds at the position \[kW\].
pub fn schedule(config: &fiz::GroupedMotors, position: i32) -> f64 {
    let last = config.schedule.len().saturating_sub(1);
    let index = usize::try_from(position).unwrap_or(0).min(last);
    config.schedule.get(index).copied().unwrap_or(0.0)
}

/// The fill of the fuel rack the engine is meant to run at: that giving the power \[kW\] at the revolutions it has \[1/s\],
/// which the field regulator holds.
fn rack_schedule(engine: &EngineView<'_>, revolutions: f64, power: f64) -> f64 {
    let rpm = 60.0 * revolutions;
    let omega = TWO_PI * revolutions;
    let friction = engine.map.friction_moment(rpm);
    let full = engine.map.fuel_moment(rpm) + friction;
    if full <= 0.0 || omega <= 0.0 {
        return 0.0;
    }
    clamp((1000.0 * power / omega + friction) / full, 0.0, 1.0)
}

/// The boost protection of the engine holds the fuel back: the rack asks for more than the air burns.
fn boost_limited(engine: &EngineView<'_>, revolutions: f64) -> bool {
    let governor = engine.governor;
    if !governor.engaged {
        return false;
    }
    let rpm = 60.0 * revolutions;
    let friction = engine.map.friction_moment(rpm);
    let full = engine.map.fuel_moment(rpm) + friction;
    governor.rack * full > engine.map.air_moment(rpm, governor.boost) + friction + BOOST_MARGIN * full
}

/// The protections which make the emergency contactor act now.
fn idle_causes(config: &fiz::EmergencyContactor, input: &CircuitInputs) -> IdleCauses {
    IdleCauses {
        overcurrent: false,
        water_temperature: config.on_temperature && input.water_hot,
        oil_temperature: config.on_temperature && input.oil_hot,
        pipe_pressure: config.pipe_pressure > 0.0 && input.brake_pipe_pressure < config.pipe_pressure,
        security: config.on_security && input.security_braking,
    }
}

/// The groups of motors the disconnector takes out (`PoweredAxlesEmergency`): the last ones, as many as hold the motors it
/// takes out of those of the circuit.
fn groups_out(config: &fiz::MotorGroups, powered_axles: i32) -> [bool; MAX_GROUPS] {
    let motors = i32::try_from(config.motors()).unwrap_or(i32::MAX);
    let motors_out = motors - powered_axles.clamp(0, motors);
    let in_series = config.in_series.max(1);
    let out = (motors_out + in_series - 1) / in_series;
    std::array::from_fn(|group| {
        i32::try_from(group).is_ok_and(|group| group >= config.groups - out && group < config.groups)
    })
}

impl GroupedState {
    /// The emergency contactor is picked up: no excitation, the engine idling, until the controller is back at 0.
    pub fn is_idle_forced(&self) -> bool {
        self.idle_causes.any()
    }

    /// The engine is held at idling: by the emergency contactor, or with the blowers of the motors standing.
    pub fn is_engine_held_idling(&self) -> bool {
        self.is_idle_forced() || self.blowers_missing
    }

    /// The start of a step: the emergency contactor by the protections acting now, the blowers, and the contactor of the
    /// excitation, the regulator holding the load from the position given on.
    pub(super) fn begin_step(
        &mut self,
        config: &fiz::GroupedMotors,
        input: &GroupedInputs,
        first_position: i32,
    ) {
        if input.position <= 0 {
            // the controller back at 0 drops the contactor and the overcurrent relays
            self.idle_causes = IdleCauses::default();
            self.groups.reset_overcurrent();
        } else {
            self.idle_causes.add(&input.idle_causes);
            self.idle_causes.overcurrent |= self.groups.is_any_tripped();
        }
        self.blowers_missing = config.emergency.without_blowers && !input.blowers;
        let powered = input.contactors && input.position >= 1;
        let holds_load = input.position >= first_position;
        // the contactor of the excitation: not with the emergency contactor picked up, nor with the vehicle's protection
        // cutting the excitation; with the engine held at idling only at the positions the regulator doesn't hold the load at
        self.excited = powered
            && !self.is_idle_forced()
            && !input.excitation_cut
            && (!self.blowers_missing || !holds_load);
    }

    /// The groups on the generator at the stage of field shunting given: their currents, voltage and moments.
    pub(super) fn step_groups(
        &mut self,
        config: &fiz::GroupedMotors,
        input: &GroupedInputs,
        stage: i32,
        source: &dyn VoltageSource,
    ) {
        let powered = input.contactors && input.position >= 1;
        let inputs = MotorGroupsInputs {
            omega: input.motor_omega,
            closed: std::array::from_fn(|group| {
                powered && !self.groups.tripped[group] && !input.groups_out[group]
            }),
            stage,
            ambient: input.ambient,
            blowers: input.blowers,
            dt: input.dt,
            ..MotorGroupsInputs::default()
        };
        self.last = self
            .groups
            .update(&config.groups, &motor_of(&config.motor), &inputs, source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disconnector_takes_the_last_groups_out() {
        let config = fiz::MotorGroups {
            groups: 3,
            in_series: 2,
            ..Default::default()
        };
        for (axles, out) in [
            (6, [false, false, false, false]),
            (5, [false, false, true, false]),
            (4, [false, false, true, false]),
            (3, [false, true, true, false]),
            (0, [true, true, true, false]),
            (9, [false, false, false, false]),
        ] {
            assert_eq!(groups_out(&config, axles), out, "{axles} axles");
        }
    }

    #[test]
    fn the_schedule_holds_past_its_ends() {
        let config = fiz::GroupedMotors {
            schedule: vec![0.0, 100.0, 250.0],
            ..Default::default()
        };
        for (position, power) in [(-1, 0.0), (0, 0.0), (1, 100.0), (2, 250.0), (7, 250.0)] {
            assert_eq!(schedule(&config, position), power);
        }
        assert_eq!(schedule(&fiz::GroupedMotors::default(), 1), 0.0);
    }

    fn step(
        config: &fiz::GroupedMotors,
        state: &mut GroupedState,
        input: &GroupedInputs,
    ) -> (bool, bool, bool) {
        state.begin_step(config, input, 4);
        (
            state.excited,
            state.is_idle_forced(),
            state.is_engine_held_idling(),
        )
    }

    #[test]
    fn the_emergency_contactor_holds_until_the_controller_is_back_at_0() {
        let config = fiz::GroupedMotors::default();
        let mut state = GroupedState::default();
        let running = GroupedInputs {
            position: 5,
            contactors: true,
            ..GroupedInputs::default()
        };
        assert_eq!(step(&config, &mut state, &running), (true, false, false));
        let hot = GroupedInputs {
            idle_causes: IdleCauses {
                oil_temperature: true,
                ..IdleCauses::default()
            },
            ..running
        };
        assert_eq!(step(&config, &mut state, &hot), (false, true, true));
        // the cause gone, it holds
        assert_eq!(step(&config, &mut state, &running), (false, true, true));
        let zero = GroupedInputs {
            position: 0,
            ..running
        };
        assert_eq!(step(&config, &mut state, &zero), (false, false, false));
        assert_eq!(step(&config, &mut state, &running), (true, false, false));
        // so does an overcurrent relay of a group, which drops out with it
        state.groups.tripped[1] = true;
        assert_eq!(step(&config, &mut state, &running), (false, true, true));
        step(&config, &mut state, &zero);
        assert_eq!(state.groups.tripped, [false; MAX_GROUPS]);
        assert_eq!(
            step(
                &config,
                &mut state,
                &GroupedInputs {
                    excitation_cut: true,
                    ..running
                }
            ),
            (false, false, false)
        );
    }

    #[test]
    fn standing_blowers_leave_the_excitation_only_where_the_regulator_holds_no_load() {
        let config = fiz::GroupedMotors {
            emergency: fiz::EmergencyContactor {
                without_blowers: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut state = GroupedState::default();
        let at = |position| GroupedInputs {
            position,
            contactors: true,
            blowers: false,
            ..GroupedInputs::default()
        };
        assert_eq!(step(&config, &mut state, &at(3)), (true, false, true));
        assert_eq!(step(&config, &mut state, &at(4)), (false, false, true));
    }
}
