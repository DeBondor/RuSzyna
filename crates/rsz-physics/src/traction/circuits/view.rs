// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselelectricmaincircuit.h, physics/components/dieselelectriccircuits.cpp, physics/components/groupedmotors/groupedmaincircuit.cpp, physics/components/st44/maincircuit.cpp
//! What the vehicle asks its main circuit for.

use rsz_vehicle_def::fiz::{
    Circuit, EimController, ExciterCircuit, GroupedMotors, RheostaticBrake, SelectiveCircuit,
};

use super::exciter::ExciterState;
use super::grouped::GroupedState;
use super::rheostatic::RheostaticBrakeState;
use super::selective::SelectiveState;
use super::{CircuitState, LEAST_SHARED_FORCE, selective_motors};
use crate::definition::VehicleDefinition;
use crate::numbers::max;
use crate::state::VehicleState;

/// The circuit of a vehicle, its definition with its state.
#[derive(Clone, Copy)]
pub struct CircuitView<'a> {
    model: Model<'a>,
    stage: i32,
    /// The brake into resistors its motors have, if they do.
    brake: Option<(&'a RheostaticBrake, &'a RheostaticBrakeState)>,
}

#[derive(Clone, Copy)]
enum Model<'a> {
    /// The motors in groups; with the circuit of the exciter, which asks for more.
    Grouped(
        &'a GroupedMotors,
        &'a GroupedState,
        Option<(&'a ExciterCircuit, &'a ExciterState)>,
    ),
    /// A branch for each of so many motors.
    Selective(&'a SelectiveCircuit, &'a SelectiveState, usize),
}

impl<'a> CircuitView<'a> {
    /// The circuit of a definition with the state of one; none if the vehicle has no such circuit.
    pub fn new(definition: &'a VehicleDefinition, state: &'a CircuitState) -> Option<Self> {
        let (model, stage) = match (definition.fiz.diesel_electric.circuit.as_ref()?, state) {
            (Circuit::Exciter(config), CircuitState::Exciter(state)) => (
                Model::Grouped(&config.motors, &state.shared, Some((config, state))),
                i32::from(state.shunting.is_any_closed()),
            ),
            (Circuit::Compound(config), CircuitState::Compound(state)) => (
                Model::Grouped(&config.motors, &state.shared, None),
                state.weakening.stage,
            ),
            (Circuit::Alternator(config), CircuitState::Alternator(state)) => (
                Model::Grouped(&config.motors, &state.shared, None),
                state.voltage_relays.stage,
            ),
            (Circuit::Selective(config), CircuitState::Selective(state)) => (
                Model::Selective(config, state, selective_motors(definition)),
                state.stage,
            ),
            _ => return None,
        };
        let brake = match (definition.fiz.diesel_electric.circuit.as_ref()?, state) {
            (Circuit::Alternator(config), CircuitState::Alternator(state)) => {
                config.brake.is_defined().then_some((&config.brake, &state.brake))
            }
            _ => None,
        };
        Some(Self { model, stage, brake })
    }

    /// The circuit the vehicle takes its current, voltage and force from now (`DieselCircuitInCharge`): not one which only
    /// follows the controllers of an EMU, nor in the shunt mode.
    pub fn in_charge(definition: &'a VehicleDefinition, state: &'a VehicleState) -> Option<Self> {
        if definition.fiz.control.eim_controller != EimController::Direct || state.controllers.shunt_mode {
            return None;
        }
        Self::new(definition, state.traction.circuit.as_ref()?)
    }

    /// The motors of the circuit brake the vehicle by themselves at the effort its dynamic brake asks for: that one gives the
    /// effort only, not the force of its `EDBrakeFmax` and `EDBrakePmax` (`HasOwnDynamicBrake`).
    pub fn has_own_dynamic_brake(&self) -> bool {
        self.brake.is_some()
    }

    /// The motors brake by themselves after the last step (`IsOwnDynamicBrakeOn`).
    pub fn is_own_dynamic_brake_on(&self) -> bool {
        self.braking().is_some()
    }

    fn braking(&self) -> Option<&'a RheostaticBrakeState> {
        self.brake.map(|(_, state)| state).filter(|state| state.closed)
    }

    /// The speed of the fans of the resistors of its brake, of their rated one.
    pub fn brake_fan_speed(&self) -> f64 {
        self.brake.map_or(0.0, |(config, state)| state.fan_speed(config))
    }

    /// The current of the generator after the last step \[A\].
    pub fn current(&self) -> f64 {
        match self.model {
            Model::Grouped(_, state, _) => state.last.current,
            Model::Selective(_, state, _) => state.motors.current,
        }
    }

    /// Its voltage \[V\].
    pub fn voltage(&self) -> f64 {
        match self.model {
            Model::Grouped(_, state, _) => state.last.voltage,
            Model::Selective(_, state, _) => state.motors.voltage,
        }
    }

    /// The current of the traction motor which carries the most \[A\].
    pub fn greatest_motor_current(&self) -> f64 {
        if let Some(brake) = self.braking() {
            return brake.greatest_current();
        }
        match self.model {
            Model::Grouped(_, state, _) => state.groups.greatest_current(),
            Model::Selective(_, state, _) => {
                let mut currents = state.motors.currents.iter().copied();
                let first = currents.next().unwrap_or(0.0);
                currents.fold(first, max)
            }
        }
    }

    /// The current the vehicle takes as that of its motors \[A\]: that of the motor which carries the most, or that of the
    /// generator where the overcurrent relay of the vehicle and its relays of field shunting go by it.
    pub fn vehicle_current(&self) -> f64 {
        match self.model {
            Model::Grouped(..) => self.greatest_motor_current(),
            Model::Selective(..) => self.current(),
        }
    }

    /// What an ammeter of the cab shows, by its number from 1 \[A\]: that of each group of motors, braking that of its resistor;
    /// the others, and any of the circuit without groups, the current of the generator.
    pub fn ammeter_current(&self, ammeter: i32) -> f64 {
        let group = match self.model {
            Model::Grouped(config, state, _) if ammeter > 0 && ammeter <= config.groups.groups => {
                usize::try_from(ammeter - 1).ok().and_then(|group| {
                    self.braking()
                        .map_or(&state.groups.currents, |brake| &brake.currents)
                        .get(group)
                })
            }
            _ => None,
        };
        group.copied().unwrap_or_else(|| self.current()).abs()
    }

    /// The motors of the circuit.
    pub fn motors(&self) -> usize {
        match self.model {
            Model::Grouped(config, ..) => config.groups.motors(),
            Model::Selective(_, _, motors) => motors,
        }
    }

    /// The moment of a motor \[N m\], in the direction it drives in.
    pub fn motor_moment(&self, motor: usize) -> f64 {
        let moments = match self.model {
            Model::Grouped(_, state, _) => &state.last.moments[..],
            Model::Selective(_, state, _) => &state.motors.moments,
        };
        moments.get(motor).copied().unwrap_or(0.0)
    }

    /// The power the generator, with its exciter, takes from the shaft of the engine \[W\].
    pub fn shaft_power(&self) -> f64 {
        match self.model {
            Model::Grouped(_, state, _) => state.shaft_power,
            Model::Selective(config, state, _) => state.shaft_power(config),
        }
    }

    /// The same at the revolutions the engine has now \[1/s\], without the exciter \[W\].
    pub fn shaft_power_at(&self, revolutions: f64) -> f64 {
        match self.model {
            Model::Grouped(..) => self.shaft_power(),
            Model::Selective(config, state, _) => state.shaft_power_at(config, revolutions),
        }
    }

    /// The power an exciter driven by the engine takes from it, counted among the engine's own needs \[W\].
    pub fn exciter_power(&self) -> f64 {
        match self.model {
            Model::Grouped(..) => 0.0,
            Model::Selective(_, state, _) => state.exciter_power(),
        }
    }

    /// The stage of field shunting, which the second controller shows.
    pub fn stage(&self) -> i32 {
        self.stage
    }

    /// A protection of the circuit holds the excitation off and the engine idling until the controller is back at 0.
    pub fn is_idle_forced(&self) -> bool {
        matches!(self.model, Model::Grouped(_, state, _) if state.is_idle_forced())
    }

    /// The engine is held at idling, by a protection or otherwise.
    pub fn is_engine_held_idling(&self) -> bool {
        matches!(self.model, Model::Grouped(_, state, _) if state.is_engine_held_idling())
    }

    /// An overcurrent relay of the circuit tripped, which shows as the fuse.
    pub fn is_overcurrent_tripped(&self) -> bool {
        matches!(self.model, Model::Grouped(_, state, _) if state.groups.is_any_tripped())
    }

    /// The current of a group of motors over which its overcurrent relay trips \[A\]; 0, the circuit has no such relays.
    pub fn overcurrent_threshold(&self) -> f64 {
        match self.model {
            Model::Grouped(config, ..) => config.groups.overcurrent,
            Model::Selective(..) => 0.0,
        }
    }

    /// The first position of the controller which closes the line contactors.
    pub fn contactors_position(&self) -> i32 {
        match self.model {
            Model::Grouped(_, _, Some((config, _))) => ExciterState::contactors_position(config),
            _ => 1,
        }
    }

    /// The position of the controller a governor with steps of the fill goes by on the position given: lower while the
    /// circuit holds the engine back.
    pub fn engine_position(&self, position: i32) -> i32 {
        match self.model {
            Model::Grouped(_, _, Some((config, state))) => state.engine_position(config, position),
            _ => position,
        }
    }

    /// The stop of the rack of the engine the circuit sets, of the full fill.
    pub fn rack_limit(&self) -> f64 {
        match self.model {
            Model::Grouped(_, _, Some((config, state))) => state.rack_limit(config),
            _ => 1.0,
        }
    }

    /// The circuit takes part in the vehicle's own drive of a diesel-electric, as the ST44 was written: it steps only with the
    /// traction, not with the reverser in neutral; the speed of each motor is that of the wheels with the slip of its
    /// wheelset against the mean of them; after it the vehicle's own overcurrent relay and relays of field shunting act,
    /// whose stage it takes as [`super::CircuitInputs::stage`].
    pub fn in_vehicle_drive(&self) -> bool {
        matches!(self.model, Model::Selective(..))
    }

    /// The switch of the emergency excitation on the desk acts on the circuit.
    pub fn has_emergency_excitation(&self) -> bool {
        matches!(self.model, Model::Selective(..))
    }

    /// The forces of the motors at the rims of their wheelsets \[N\] made the shares of the tractive force each wheelset
    /// carries: the share of each is its number divided by what this gives; 0, the powered wheelsets carry it alike.
    pub fn share_force(&self, forces: &mut [f64], powered_axles: i32) -> f64 {
        match self.model {
            Model::Grouped(..) => {
                let (mut force, mut magnitude) = (0.0, 0.0);
                for each in forces.iter() {
                    force += each;
                    magnitude += each.abs();
                }
                // where they are more than a little and mostly of one sign
                if force.abs() > LEAST_SHARED_FORCE && force.abs() > 0.5 * magnitude {
                    forces.iter_mut().for_each(|share| *share /= force);
                    1.0
                } else {
                    0.0
                }
            }
            // as their motors give it, of whatever sign: the forces of the powered ones, divided by their sum
            Model::Selective(_, _, motors) => {
                let powered = usize::try_from(powered_axles).unwrap_or(0);
                if powered == 0 || powered > motors.min(forces.len()) {
                    return 0.0;
                }
                let (carrying, idle) = forces.split_at_mut(powered);
                let shared = carrying.iter().fold(0.0, |sum, each| sum + each);
                if shared.abs() <= 1e-9 {
                    return 0.0;
                }
                idle.fill(0.0);
                shared
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz;

    use super::*;

    fn definition(circuit: Circuit) -> std::sync::Arc<VehicleDefinition> {
        let mut fiz = crate::rig::wagon();
        fiz.diesel_electric.circuit = Some(circuit);
        fiz.wheels.axles = 6;
        VehicleDefinition::new("test", fiz).expect("a definition")
    }

    fn grouped() -> GroupedMotors {
        GroupedMotors {
            groups: fiz::MotorGroups {
                groups: 2,
                in_series: 2,
                overcurrent: 900.0,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn the_shares_of_the_forces_need_most_of_them_the_same_way() {
        let definition = definition(Circuit::Compound(Box::new(fiz::CompoundCircuit {
            motors: grouped(),
            ..Default::default()
        })));
        let state = CircuitState::new(
            definition
                .fiz
                .diesel_electric
                .circuit
                .as_ref()
                .expect("a circuit"),
        );
        let view = CircuitView::new(&definition, &state).expect("the circuit");
        let mut forces = [1000.0, 3000.0];
        assert_eq!((view.share_force(&mut forces, 2), forces), (1.0, [0.25, 0.75]));
        for unshared in [[60.0, 40.0], [1000.0, -500.0]] {
            let mut forces = unshared;
            assert_eq!((view.share_force(&mut forces, 2), forces), (0.0, unshared));
        }
        assert_eq!((view.motors(), view.overcurrent_threshold()), (4, 900.0));
    }

    #[test]
    fn with_a_branch_for_each_motor_only_the_powered_wheelsets_share() {
        let definition = definition(Circuit::Selective(Box::default()));
        let state = CircuitState::new(
            definition
                .fiz
                .diesel_electric
                .circuit
                .as_ref()
                .expect("a circuit"),
        );
        let view = CircuitView::new(&definition, &state).expect("the circuit");
        let mut forces = [10.0, -30.0, 5.0, 7.0];
        assert_eq!(
            (view.share_force(&mut forces, 3), forces),
            (-15.0, [10.0, -30.0, 5.0, 0.0])
        );
        for (axles, forces) in [(0, [1.0, 2.0]), (3, [1.0, 2.0]), (2, [1.0, -1.0])] {
            let mut forces = forces;
            assert_eq!(view.share_force(&mut forces, axles), 0.0);
        }
        assert!(view.in_vehicle_drive() && view.has_emergency_excitation());
        assert_eq!(view.motors(), 6);
    }

    #[test]
    fn the_ammeters_show_the_groups_and_then_the_generator() {
        let definition = definition(Circuit::Compound(Box::new(fiz::CompoundCircuit {
            motors: grouped(),
            ..Default::default()
        })));
        let mut state = CircuitState::new(
            definition
                .fiz
                .diesel_electric
                .circuit
                .as_ref()
                .expect("a circuit"),
        );
        if let CircuitState::Compound(state) = &mut state {
            state.shared.groups.currents = [-300.0, 420.0, 0.0, 0.0];
            state.shared.last.current = 720.0;
        }
        let view = CircuitView::new(&definition, &state).expect("the circuit");
        let shown = [0, 1, 2, 3].map(|ammeter| view.ammeter_current(ammeter));
        assert_eq!(shown, [720.0, 300.0, 420.0, 720.0]);
        assert_eq!(
            (view.vehicle_current(), view.greatest_motor_current()),
            (420.0, 420.0)
        );
    }
}
