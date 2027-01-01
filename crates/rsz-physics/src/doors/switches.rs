// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/doors.cpp (the switches)
//! What the cab and the passengers do with the doors.

use super::step::{self, DoorInputs};
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::definition::VehicleDefinition;
use crate::doors::fold::Rocking;
use crate::event::VehicleSound;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::{DoorClosure, LoadExchange, Scope, Side, TWO_PI};

/// Whether the vehicle has any low voltage, 24 V or 110 V.
fn has_low_voltage(state: &VehicleState) -> bool {
    let supply = &state.electrics.low_voltage;
    supply.power_24v || supply.power_110v
}

/// Whether the doors have the voltage they work on (`doors_powered`).
pub fn doors_powered(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let voltage = definition.fiz.doors.voltage;
    if voltage == 0.0 {
        true
    } else if voltage == 24.0 {
        has_low_voltage(state)
    } else {
        voltage == 110.0 && state.electrics.low_voltage.power_110v
    }
}

/// The doors and their steps move.
pub fn update_doors(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let inputs = DoorInputs {
        speed: own.state.body.speed,
        powered: doors_powered(own.definition, own.state),
        multiple_unit: own.definition.is_multiple_unit(),
        exchanging_load: own
            .state
            .load
            .exchange
            .any(LoadExchange::LOADING.with(LoadExchange::UNLOADING)),
    };
    let VehicleState { doors, rng, .. } = own.state;
    step::step(&own.definition.fiz.doors, doors, &inputs, dt, || Rocking {
        amplitude: rng.range(1.0, 2.5) as f32,
        frequency: rng.range(0.25, 0.5) as f32,
        phase: rng.range(0.0, TWO_PI) as f32,
    });
}

/// How the doors of this vehicle stand, for the lamp of the driver. A train shows the worst of its vehicles.
pub fn door_closure(turn: &mut Turn<'_, '_>) -> DoorClosure {
    closure_of(turn.definition(), turn.state())
}

/// The same for a vehicle outside of its turn.
pub fn closure_of(definition: &VehicleDefinition, state: &VehicleState) -> DoorClosure {
    step::closure(&definition.fiz.doors, &state.doors)
}

/// The lamp of the closed doors by the doors of the whole train: lit for locked ones, blinking for released ones, dark for open
/// ones (`door_closure_lamp`).
pub fn door_closure_lamp(consist: DoorClosure, blink: bool) -> bool {
    match consist {
        DoorClosure::Locked => true,
        DoorClosure::Released => blink,
        DoorClosure::Open | DoorClosure::None => false,
    }
}

/// The lamp of the closed doors in the cab of this vehicle: by the doors of the train with `DoorClosureSignal`, otherwise by the
/// lock of its own (`door_closure_lamp_lit`).
pub fn door_closure_lamp_lit(
    definition: &VehicleDefinition,
    state: &VehicleState,
    consist: DoorClosure,
    blink: bool,
) -> bool {
    if definition.fiz.doors.closure_signal {
        door_closure_lamp(consist, blink)
    } else {
        state.doors.locked
    }
}

/// 1 or 0, as the commands of the cable have a switch turned on or off.
fn on_off(on: bool) -> f64 {
    if on { 1.0 } else { 0.0 }
}

/// How the commands of the cable name a side: 1 the left one of the driver of the front cab, 2 the other one. Seen from the rear
/// cab the vehicle is turned round.
fn side_number(state: &VehicleState, side: Side) -> f64 {
    let one = if state.cab.active > 0 {
        Side::Left
    } else {
        Side::Right
    };
    if side == one { 1.0 } else { 2.0 }
}

/// The permit of a side of this vehicle, by the control cable.
pub fn permit_doors_local(turn: &mut Turn<'_, '_>, side: Side, on: bool) {
    let door = &mut turn.state_mut().doors.sides[side];
    let given = on && !door.open_permit;
    door.open_permit = on;
    if given {
        turn.sound(VehicleSound::DoorPermit(side));
    }
}

/// [`crate::VehicleCommand::PermitDoors`].
pub fn permit_doors(turn: &mut Turn<'_, '_>, side: Side, on: bool, scope: Scope) -> CommandResult {
    let before = turn.state().doors.sides[side].open_permit;
    permit_doors_local(turn, side, on);
    let sign = if on { 1.0 } else { -1.0 };
    let value = sign * side_number(turn.state(), side);
    notify(turn, scope, WireCommand::DoorPermit, value);
    // asked after the command went along the train, as the original does
    Ok(turn.state().doors.sides[side].open_permit != before)
}

/// [`crate::VehicleCommand::ChangeDoorPermitPreset`].
pub fn change_door_permit_preset(turn: &mut Turn<'_, '_>, change: i32, scope: Scope) -> CommandResult {
    let before = turn.state().doors.permit_preset;
    let presets = &turn.definition().fiz.doors.permit_presets;
    let last = i32::try_from(presets.len()).unwrap_or(i32::MAX) - 1;
    let position = before.saturating_add(change).min(last).max(0);
    let Some(doors) = usize::try_from(position)
        .ok()
        .and_then(|position| presets.get(position).copied())
    else {
        return Ok(false);
    };
    turn.state_mut().doors.permit_preset = position;
    let left = if turn.state().cab.active > 0 {
        Side::Left
    } else {
        Side::Right
    };
    permit_doors(turn, left, doors & 1 != 0, scope)?;
    permit_doors(turn, left.other(), doors & 2 != 0, scope)?;
    Ok(turn.state().doors.permit_preset != before)
}

/// [`crate::VehicleCommand::PermitDoorStep`].
pub fn permit_door_step(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let before = std::mem::replace(&mut turn.state_mut().doors.step_enabled, on);
    notify(turn, scope, WireCommand::DoorStep, on_off(on));
    Ok(before != on)
}

/// [`crate::VehicleCommand::ChangeDoorControlMode`]. Doors put under the control of the cab open at once, in the whole train
/// whatever the scope was.
pub fn change_door_control_mode(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let before = std::mem::replace(&mut turn.state_mut().doors.remote_only, on);
    notify(turn, scope, WireCommand::DoorMode, on_off(on));
    if on {
        operate_doors(turn, Side::Left, true, Scope::Consist)?;
        operate_doors(turn, Side::Right, true, Scope::Consist)?;
    }
    Ok(before != on)
}

/// [`crate::VehicleCommand::OperateDoors`]: from the door itself in the scope of the vehicle, otherwise from the cab, which takes
/// the low voltage. The command goes along the train even if the doors of this vehicle are as asked already.
pub fn operate_doors(turn: &mut Turn<'_, '_>, side: Side, open: bool, scope: Scope) -> CommandResult {
    let state = turn.state_mut();
    let powered = has_low_voltage(state);
    let door = &mut state.doors.sides[side];
    if scope == Scope::Local {
        door.local_open = open;
        door.local_close = !open;
        return Ok(true);
    }
    if powered {
        door.remote_open = open;
        door.remote_close = !open;
    }
    let command = if open {
        WireCommand::DoorOpen
    } else {
        WireCommand::DoorClose
    };
    let value = side_number(state, side);
    notify(turn, scope, command, value);
    Ok(powered)
}

/// [`crate::VehicleCommand::LockDoors`].
pub fn lock_doors(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let before = std::mem::replace(&mut turn.state_mut().doors.lock_enabled, on);
    notify(turn, scope, WireCommand::DoorLock, on_off(on));
    Ok(before != on)
}

/// [`crate::VehicleCommand::SignalDeparture`]. A signal which is as asked already isn't sent along the train.
pub fn signal_departure(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let signal = &mut turn.state_mut().cab.departure_signal;
    if *signal == on {
        return Ok(false);
    }
    *signal = on;
    notify(turn, scope, WireCommand::DepartureSignal, on_off(on));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use crate::event::{Event, VehicleSound};
    use crate::types::{Scope, Side};
    use crate::{VehicleCommand, rig::Rig};

    #[test]
    fn a_permit_is_heard_once_and_at_its_side() {
        let mut rig = Rig::new();
        let wagon = rig.wagon("wagon");
        let mut heard = |side, on| {
            let scope = Scope::Local;
            let command = VehicleCommand::PermitDoors { side, on, scope };
            rig.fleet.command(wagon, command).expect("a wagon takes it");
            let events = rig.vehicle_mut(wagon).state.outbox.take_events();
            let permit = |event| match event {
                Event::Sound {
                    sound: VehicleSound::DoorPermit(side),
                    ..
                } => Some(side),
                _ => None,
            };
            events.into_iter().filter_map(permit).collect::<Vec<Side>>()
        };
        assert_eq!(heard(Side::Left, true), [Side::Left]);
        assert_eq!(heard(Side::Left, true), []);
        assert_eq!(heard(Side::Right, true), [Side::Right]);
        assert_eq!(heard(Side::Right, false), []);
    }
}
