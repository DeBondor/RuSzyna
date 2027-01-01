// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (BrakeLevelSet, BrakeLevelAdd, IncBrakeLevelOld, DecBrakeLevelOld, IncLocalBrakeLevel, DecLocalBrakeLevel, EpFuseSwitch, AntiSlippingButton, AntiSlippingBrake, AlarmChainSwitch, BrakeReleaser, UniversalBrakeButton, SwitchEPBrake, EPBrakeControlPowered, BrakeDelaySwitch)
//! What the driver does with the brakes: the driver's valve, the independent brake, the releaser, the switches.

use rsz_brakes::flow::{max, min};
use rsz_brakes::{BrakeDelays, BrakeStatus, HandleKind, HandlePosition, UniversalButtons};
use rsz_vehicle_def::fiz::{AntiSlipBrake, Couplings};

use crate::body::sleep;
use crate::commands::CommandResult;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::wire::WireCommand;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::INDEPENDENT_BRAKE_STEPS;

/// The pressure of the brake pipe the definition gives a position of the driver's valve \[bar\]; 0 for one it doesn't give.
pub(crate) fn table_pressure(definition: &VehicleDefinition, position: i32) -> f64 {
    let table = &definition.fiz.brakes.pressure_table;
    table.get(&position).map_or(0.0, |entry| entry.pipe)
}

/// Puts the driver's valve into a position, also one between two (`BrakeLevelSet`). The only way it is moved. True if that
/// changed anything: the original gives nothing back.
pub fn brake_level_set(turn: &mut Turn<'_, '_>, position: f64) -> CommandResult {
    if turn.state().air.brakes.levers.handle_smooth == position {
        return Ok(false);
    }
    let own = turn.own();
    let brakes = &mut own.state.air.brakes;
    let (lowest, highest) = (
        brakes.handle.position(HandlePosition::Min),
        brakes.handle.position(HandlePosition::Max),
    );
    // not `clamp`, for a handle with its ends the other way round
    let position = if position < lowest {
        lowest
    } else if position > highest {
        highest
    } else {
        position
    };
    let levers = &mut brakes.levers;
    levers.handle_smooth = position;
    levers.handle_real = position;
    let target = position.floor() as i32; // cut off and not rounded, for the positions between

    let positions = own.definition.fiz.brakes.handle_positions;
    // that of the position at the start for the whole movement
    let pressure_before = levers.table_pressure;
    while target > levers.handle && positions > 0 && levers.handle < positions {
        // the stabiliser takes over the pressure of the pipe as the handle leaves the filling positions
        if pressure_before < 0.0 && table_pressure(own.definition, levers.handle) > 0.0 {
            brakes.pipe_limiter_pressure = own.state.air.brake_pipe.pressure;
        }
        levers.handle += 1;
    }
    let cut_off = if own.definition.brakes.handle == HandleKind::FV4a {
        -2
    } else {
        -1
    };
    while target < levers.handle && positions > 0 && levers.handle > cut_off {
        levers.handle -= 1;
    }
    levers.table_pressure = table_pressure(own.definition, levers.handle);
    Ok(true)
}

/// Moves the driver's valve by so many positions. Returns whether it can go on that way (`BrakeLevelAdd`).
pub fn brake_level_add(turn: &mut Turn<'_, '_>, delta: f64) -> CommandResult {
    let target = turn.state().air.brakes.levers.handle_smooth + delta;
    brake_level_set(turn, target)?;
    let levers = &turn.state().air.brakes.levers;
    Ok(if delta > 0.0 {
        levers.handle_smooth < f64::from(turn.definition().fiz.brakes.handle_positions)
    } else {
        levers.handle > -1
    })
}

/// The way of the independent brake in a movement of its lever, in single precision as in the original.
fn independent_step(speed: f32) -> f64 {
    f64::from(speed / INDEPENDENT_BRAKE_STEPS as f32)
}

/// Moves the lever of the independent brake on. Returns false with it at its end already (`IncLocalBrakeLevel`).
pub fn inc_local_brake_level(turn: &mut Turn<'_, '_>, speed: f32) -> CommandResult {
    let lever = &mut turn.state_mut().air.brakes.levers.independent;
    if *lever < 1.0 {
        *lever = min(1.0, *lever + independent_step(speed));
        sleep::wake_for_brake(turn);
        return Ok(true);
    }
    Ok(false)
}

/// Moves the lever of the independent brake back. Returns false with it at its end already (`DecLocalBrakeLevel`).
pub fn dec_local_brake_level(turn: &mut Turn<'_, '_>, speed: f32) -> CommandResult {
    let lever = &mut turn.state_mut().air.brakes.levers.independent;
    if *lever > 0.0 {
        *lever = max(0.0, *lever - independent_step(speed));
        sleep::wake_for_brake(turn);
        return Ok(true);
    }
    Ok(false)
}

/// Sets a switch. Returns whether that changed it.
fn switch(state: &mut bool, on: bool) -> CommandResult {
    let changes = *state != on;
    *state = on;
    Ok(changes)
}

/// Switches the fuse of the electropneumatic brake (`EpFuseSwitch`).
pub fn ep_fuse_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    switch(&mut turn.state_mut().air.brakes.ep_fuse, on)
}

/// Pulls the alarm chain, or puts it back (`AlarmChainSwitch`).
pub fn alarm_chain_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    switch(&mut turn.state_mut().air.brakes.alarm_chain, on)
}

/// The wheels slip: the anti-slip brake worked by hand lets the pressure go. Returns whether there is one
/// (`AntiSlippingBrake`).
pub fn anti_slipping_brake(turn: &mut Turn<'_, '_>) -> bool {
    let own = turn.own();
    if own.definition.fiz.brakes.anti_slip != AntiSlipBrake::Manual {
        return false;
    }
    let brakes = &mut own.state.air.brakes;
    brakes.distributor.base_mut().set_anti_slip(false, true);
    brakes.anti_slip_timer = 0.0;
    true
}

/// The button of the anti-slip brake (`AntiSlippingButton`).
pub fn anti_slipping_button(turn: &mut Turn<'_, '_>) -> CommandResult {
    Ok(anti_slipping_brake(turn))
}

/// Pulls the releaser of the distributor or lets it go, here and along the train. Returns false only where it couldn't be
/// passed on (`BrakeReleaser`).
pub fn brake_releaser(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let own = turn.own();
    // the pressure switch can forbid it under power
    let forbidden = own.state.traction.main.relays.pressure_switch
        && own.definition.fiz.brakes.releaser_only_at_no_power
        && !positions::is_no_power(own.definition, own.state);
    if !on || !forbidden {
        own.state.air.brakes.distributor.base_mut().set_releaser(on);
    }
    let cab = own.state.cab.active;
    if cab == 0 {
        return Ok(true);
    }
    let value = if on { 1.0 } else { 0.0 };
    Ok(send_ctrl_to_next(
        turn,
        WireCommand::BrakeReleaser,
        value,
        f64::from(cab),
        Couplings::CONTROL,
    ))
}

/// Presses or lets go one of the buttons with a freely chosen meaning (`UniversalBrakeButton`).
pub fn universal_brake_button(turn: &mut Turn<'_, '_>, button: usize, on: bool) -> CommandResult {
    let own = turn.own();
    let actions = own.definition.fiz.brakes.universal_buttons;
    let voltage = &own.state.electrics.low_voltage;
    let powered = voltage.power_24v || voltage.power_110v;
    let brakes = &mut own.state.air.brakes;
    let mut pressed_now = false;
    if let Some(pressed) = brakes.universal_buttons.get_mut(button) {
        pressed_now = on && !*pressed;
        *pressed = on;
    }
    let mut asked = UniversalButtons::NONE;
    if powered {
        for (pressed, action) in brakes.universal_buttons.iter().zip(actions) {
            if *pressed {
                asked.insert(known_buttons(action));
            }
        }
    }
    brakes.distributor.base_mut().buttons = asked;
    brakes.handle.base_mut().buttons = asked;
    brakes.independent_handle.base_mut().buttons = asked;
    brakes.pipe_lock.unlock_pressed = asked.contains(UniversalButtons::UNLOCK_PIPE);

    // each press switches the limit over, holding the button doesn't
    let own_action = known_buttons(actions.get(button).copied().unwrap_or(0));
    if pressed_now
        && powered
        && own_action.contains(UniversalButtons::DYNAMIC_BRAKE_LIMIT)
        && let Some(config) = own.definition.drive(own.state.traction.supply_system)
        && let Some(motor) = &mut own.state.traction.induction
    {
        motor.toggle_braking_limit(config);
    }

    // the original pulls the releaser only if all three buttons have it among their actions
    let common = known_buttons(actions[0] & actions[1] & actions[2]);
    if common.contains(UniversalButtons::RELEASE) {
        brake_releaser(turn, asked.contains(UniversalButtons::RELEASE))?;
    }
    Ok(true)
}

/// The actions of a button by the number in the definition, without those which mean nothing.
fn known_buttons(action: i32) -> UniversalButtons {
    [
        UniversalButtons::RELEASE,
        UniversalButtons::UNLOCK_PIPE,
        UniversalButtons::HIGH_PRESSURE,
        UniversalButtons::OVERLOAD,
        UniversalButtons::ANTI_SLIP_BRAKE,
        UniversalButtons::DYNAMIC_BRAKE_LIMIT,
    ]
    .into_iter()
    .filter(|button| button.bits() & action.cast_unsigned() != 0)
    .fold(UniversalButtons::NONE, |all, button| all | button)
}

/// Whether the control of the electropneumatic brake has its supply (`EPBrakeControlPowered`).
pub fn ep_brake_control_powered(state: &VehicleState) -> bool {
    state.electrics.low_voltage.power_24v && state.controllers.direction != 0 && state.air.brakes.ep_fuse
}

/// Switches the electropneumatic brake of a St113 handle on in the strength its position asks for, or off, here and along
/// the train. Always returns false, as the original (`SwitchEPBrake`).
pub fn switch_ep_brake(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let own = turn.own();
    if own.definition.brakes.handle != HandleKind::St113 || own.state.cab.occupied == 0 {
        return Ok(false);
    }
    let powered = ep_brake_control_powered(own.state);
    let brakes = &mut own.state.air.brakes;
    brakes.ep_force = if on && powered { brakes.handle.ep() } else { 0.0 };
    let force = brakes.ep_force;
    brakes.distributor.set_ep(force);
    let direction = f64::from(own.state.cab.active);
    send_ctrl_to_next(turn, WireCommand::Brake, force, direction, Couplings::CONTROL);
    Ok(false)
}

/// Sets the delay of the brake, here and along the train. Returns whether that changed it (`BrakeDelaySwitch`).
pub fn brake_delay_switch(turn: &mut Turn<'_, '_>, setting: BrakeDelays) -> CommandResult {
    let state = turn.state_mut();
    let brakes = &mut state.air.brakes;
    if !brakes.distributor.base_mut().set_delay(setting) {
        return Ok(false);
    }
    brakes.delay_setting = setting;
    let status = &mut brakes.distributor.base_mut().status;
    status.remove(BrakeStatus::ANTI_SLIP_RELEASE);
    let cab = state.cab.active;
    if cab != 0 {
        let value = f64::from(setting.bits());
        send_ctrl_to_next(
            turn,
            WireCommand::BrakeDelay,
            value,
            f64::from(cab),
            Couplings::CONTROL,
        );
    }
    Ok(true)
}
