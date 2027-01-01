// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (IsMainCtrlNoPowerPos and the others)
//! What a position of a controller means. Everybody asks this, so it depends on the definition and the state alone.

use rsz_vehicle_def::fiz::{EimController, UniversalEmergency};

use crate::definition::VehicleDefinition;
use crate::state::VehicleState;
use crate::types::{FAULT_OFFSET, Faults};

/// The delays of the contactors of a vehicle \[s\], those of a faulty one out of reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delays {
    /// Before the first position (`InitialCtrlDelay`).
    pub initial: f64,
    /// Before the next position up (`CtrlDelay`).
    pub up: f64,
    /// Before the next position down (`CtrlDownDelay`).
    pub down: f64,
}

/// The delays of the contactors (`SetEquipmentFaults`): broken control circuits never make the first position, a camshaft
/// which stands never moves.
pub fn delays(definition: &VehicleDefinition, state: &VehicleState) -> Delays {
    let control = &definition.fiz.control;
    let faults = state.body.faults;
    let late = |delay: f64, fault: Faults| {
        if faults.has(fault) {
            delay + FAULT_OFFSET
        } else {
            delay
        }
    };
    Delays {
        initial: late(control.initial_delay, Faults::CONTROL),
        up: late(control.delay, Faults::CAMSHAFT),
        down: late(control.down_delay, Faults::CAMSHAFT),
    }
}

/// How many positions of the master controller under the others are the emergency brake (`EIMCtrlEmergencyPositions`).
pub fn emergency_positions(definition: &VehicleDefinition) -> i32 {
    let control = &definition.fiz.control;
    i32::from(control.eim_controller == EimController::Elf && control.eim_main_emergency)
}

/// How many of the first positions of the universal controller are the emergency brake (`UniCtrlEmergencyPositions`).
pub fn universal_emergency_positions(definition: &VehicleDefinition) -> i32 {
    definition.fiz.control.universal_emergency_positions()
}

/// The universal controller stands in an emergency brake position which leaves the brake pipe charged: the brakes of the unit
/// brake with all they have (`IsMainCtrlEmergencyLoop`).
pub fn in_emergency_loop(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.main < universal_emergency_positions(definition)
        && definition.fiz.control.universal.emergency == UniversalEmergency::Blending
}

/// The highest position of the master controller which gives no power (`MainCtrlNoPowerPos`).
pub fn no_power(definition: &VehicleDefinition) -> i32 {
    let control = &definition.fiz.control;
    match control.eim_controller {
        EimController::Pace => 3,
        EimController::Elf => 3 + emergency_positions(definition),
        EimController::List => control.universal.no_power_position,
        EimController::Direct => 0,
    }
}

/// The master controller is where it gives no power (`IsMainCtrlNoPowerPos`).
pub fn is_no_power(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.main <= no_power(definition)
}

/// Its camshaft or its contactors are there (`IsMainCtrlActualNoPowerPos`).
pub fn is_actual_no_power(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.main_actual <= no_power(definition)
}

/// The master controller is as far as it goes (`IsMainCtrlMaxPowerPos`).
pub fn is_max_power(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.main == definition.fiz.control.main_positions
}

/// How far over the last position without power the master controller is, under 0 for the ones which brake
/// (`MainCtrlPowerPos`).
pub fn power_position(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    state.controllers.main.saturating_sub(no_power(definition))
}

/// The master controller asks for the emergency brake (`IsMainCtrlEmergencyPos`).
pub fn is_emergency(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.main < emergency_positions(definition) + universal_emergency_positions(definition)
}

/// The position sent to the other vehicles of the train (`MainCtrlPosForCoupled`). The emergency brake itself reaches them
/// through the brake pipe, emptied by the vehicle driven from.
pub fn for_coupled(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    state
        .controllers
        .main
        .saturating_sub(emergency_positions(definition))
        .max(0)
}

/// The position of the own controller for one which came along the train (`MainCtrlPosFromCoupled`).
pub fn from_coupled(definition: &VehicleDefinition, position: i32) -> i32 {
    position.saturating_add(emergency_positions(definition))
}

/// The field can't be shunted with the master controller where it is (`IsScndCtrlLockedByMainCtrl`): some locomotives only
/// let it on the positions without resistors.
pub fn is_second_locked(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    if !definition.fiz.control.shunt_resistive_lock {
        return false;
    }
    let row = usize::try_from(state.controllers.main)
        .ok()
        .and_then(|main| definition.fiz.series.resistors.get(main));
    // a position past the table has no resistors in the original either: its row is zero
    is_no_power(definition, state) || row.is_some_and(|row| row.resistance >= 0.01)
}

/// The second controller falls back to 0 where the master controller locks it, whoever moved that
/// (`ScndCtrlResistiveLockCheck`).
pub fn check_second_lock(definition: &VehicleDefinition, state: &mut VehicleState) {
    if state.controllers.second > 0 && !definition.fiz.control.coupled && is_second_locked(definition, state)
    {
        state.controllers.second = 0;
    }
}

/// The position of the second controller as the cab shows it (`GetVirtualScndPos`): -1 for the ED brake of an ET42.
pub fn virtual_second(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    let braking = state.air.brakes.electrodynamic.on && state.controllers.second == 0;
    if definition.train_kind() == rsz_vehicle_def::fiz::TrainKind::Et42 && braking {
        return -1;
    }
    state.controllers.second
}

/// The second controller gives nothing (`IsScndCtrlNoPowerPos`); of a vehicle with a speed control it never does.
pub fn is_second_no_power(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.second == 0 || definition.fiz.control.speed_control.present
}

/// The second controller is as far as it goes (`IsScndCtrlMaxPowerPos`).
pub fn is_second_max_power(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let control = &definition.fiz.control;
    state.controllers.second == control.second_positions || control.speed_control.present
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::ResistorPosition;

    use super::*;
    use crate::rig::Rig;

    #[test]
    fn the_field_is_shunted_only_without_resistors() {
        let mut rig = Rig::new();
        let id = rig.add_with("engine", |fiz| {
            fiz.control.shunt_resistive_lock = true;
            fiz.control.main_positions = 2;
            let row = |resistance| ResistorPosition {
                resistance,
                ..ResistorPosition::default()
            };
            fiz.series.resistors = vec![row(0.0), row(5.0), row(0.0)];
        });
        let vehicle = rig.vehicle_mut(id);
        let (definition, state) = vehicle.parts();
        for (main, second) in [(0, 0), (1, 0), (2, 3)] {
            state.controllers.main = main;
            state.controllers.second = 3;
            check_second_lock(definition, state);
            assert_eq!(state.controllers.second, second, "position {main}");
        }
        assert!(is_max_power(definition, state) && !is_no_power(definition, state));
    }

    #[test]
    fn the_emergency_position_of_a_four_position_controller_stays_in_its_vehicle() {
        let mut rig = Rig::new();
        let id = rig.add_with("unit", |fiz| {
            fiz.control.eim_controller = EimController::Elf;
            fiz.control.eim_main_emergency = true;
        });
        let (definition, state) = rig.vehicle_mut(id).parts();
        assert_eq!(state.controllers.main, 4);
        assert!(is_no_power(definition, state));
        assert_eq!(for_coupled(definition, state), 3);
        assert_eq!(from_coupled(definition, 3), 4);
        state.controllers.main = 0;
        assert!(is_emergency(definition, state));
        assert_eq!(for_coupled(definition, state), 0);
    }

    #[test]
    fn a_fault_puts_the_delays_out_of_reach() {
        let mut rig = Rig::new();
        let id = rig.add_with("engine", |fiz| {
            fiz.control.initial_delay = 0.5;
            fiz.control.delay = 0.25;
        });
        let (definition, state) = rig.vehicle_mut(id).parts();
        state.body.faults = Faults::CAMSHAFT;
        let delays = delays(definition, state);
        assert_eq!(delays.initial, 0.5);
        assert!(delays.up > 1e8 && delays.down > 1e8);
    }
}
