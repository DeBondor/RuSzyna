// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (HeatingCheck, HeatingSwitch, HeatingSwitch_)
//! The electric heating of the train and the generator which feeds it.

use rsz_vehicle_def::fiz::{Generator, SourceDetails, SourceKind};

use super::sources::{main_circuit_powered, traction_supply_voltage};
use super::state::Heating;
use super::train_line::{is_heated_by_train, trainset_high_voltage};
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::fleet::{Own, Turn};
use crate::numbers::{clamp, lerp};
use crate::types::Scope;

/// The voltage from which the heating works \[V\].
const LEAST_VOLTAGE: f64 = 0.1;

impl Heating {
    /// The generator turned by the main engine.
    fn turn_generator(&mut self, generator: &Generator, revolutions: f64) {
        self.generator_revolutions = revolutions;
        let speed = revolutions.abs();
        let voltage = if !self.allowed {
            0.0
        } else if speed < generator.min_revolutions {
            generator.min_voltage * speed / generator.min_revolutions
        } else {
            let share =
                (speed - generator.min_revolutions) / (generator.max_revolutions - generator.min_revolutions);
            lerp(
                generator.min_voltage,
                generator.max_voltage,
                clamp(share, 0.0, 1.0),
            )
        };
        // 0 of an engine which stands
        let sign = if revolutions > 0.0 {
            1.0
        } else if revolutions < 0.0 {
            -1.0
        } else {
            0.0
        };
        self.generator_voltage = voltage * sign;
    }
}

/// The heating of the train.
pub fn heating_check(turn: &mut Turn<'_, '_>, _dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let source = &definition.fiz.power.heating;
    if let SourceDetails::Generator(generator) = &source.details
        && generator.on_main_engine
        && generator.max_revolutions > 0.0
    {
        let revolutions = state.traction.revolutions;
        state.electrics.heating.turn_generator(generator, revolutions);
    }
    // locked with the converter by the pressure switch of the pantographs, and back by itself with their air: in the original
    // since eu07/maszyna#620. Its switch stays as the driver left it
    if !state.electrics.heating.allowed || state.electrics.pantograph_air.pressure_lock {
        state.electrics.heating.on = false;
        return;
    }
    if definition.steam.is_some() {
        // heated by its own steam, as long as the boiler gives any
        state.electrics.heating.on = state.traction.main.line_breaker.closed;
        return;
    }
    let turn = &mut *turn;
    let source = &turn.definition().fiz.power.heating;
    let electrics = &turn.state().electrics;
    let voltage = match source.kind {
        SourceKind::Generator => electrics.heating.generator_voltage,
        SourceKind::CurrentCollector => electrics.pantograph_circuit.supply_voltage,
        SourceKind::PowerCable if is_heated_by_train(&source.details) => trainset_high_voltage(turn),
        SourceKind::Main if main_circuit_powered(turn) => traction_supply_voltage(turn),
        _ => 0.0,
    };
    // the definition gives kilowatts
    let current = 1000.0 * turn.definition().fiz.heating.power / voltage;
    let state = turn.state_mut();
    state.electrics.heating.on = voltage > LEAST_VOLTAGE;
    if state.electrics.heating.on {
        state.traction.line_current += current;
    }
}

/// [`crate::VehicleCommand::HeatingSwitch`].
pub fn heating_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let before = turn.state().electrics.heating.allowed;
    heating_switch_local(turn, on);
    notify(turn, scope, WireCommand::HeatingSwitch, f64::from(u8::from(on)));
    Ok(turn.state().electrics.heating.allowed != before)
}

/// The heating of this vehicle, by the control cable (`HeatingSwitch_`).
pub fn heating_switch_local(turn: &mut Turn<'_, '_>, on: bool) {
    turn.state_mut().electrics.heating.allowed = on;
}
