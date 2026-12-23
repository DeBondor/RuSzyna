// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (ConverterCheck, ConverterSwitch), physics/components/maincircuit.h (PowerConverter)
//! The converter, which gives the 110 V circuits their voltage, and its overload relay.

use rsz_vehicle_def::fiz::{Start, Starts};

use super::sources::main_circuit_powered;
use super::state::PowerConverter;
use super::train_line::trainset_high_voltage;
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::fleet::{Own, Turn};
use crate::types::{Faults, Scope};

/// What the converter depends on in the step (`ConverterSupply`).
#[derive(Clone, Copy, Debug, Default)]
struct ConverterSupply {
    line_breaker_closed: bool,
    low_voltage_24v: bool,
    direction_set: bool,
    /// The pressure lock of the pantographs.
    pressure_lock: bool,
    /// The main circuit has its voltage, or for a vehicle without a power of its own the train line.
    high_voltage: bool,
    damaged: bool,
}

impl PowerConverter {
    /// Resets the overload relay of the converter and the heating, which needs the low voltage. Returns whether it had tripped
    /// (`ResetOverloadRelay`).
    pub fn reset_overload_relay(&mut self, low_voltage: bool) -> bool {
        let reset = self.overloaded && low_voltage;
        self.overloaded &= !low_voltage;
        reset
    }

    /// The converter in the step (`Update`).
    fn update(&mut self, starts: &Starts, supply: ConverterSupply, dt: f64) {
        if starts.converter != Start::Disabled && starts.converter_overload_with_line_breaker {
            self.overloaded |= !supply.line_breaker_closed && supply.low_voltage_24v;
        }
        match starts.converter {
            Start::Disabled => {
                // the vehicle has none
                self.allowed = false;
                return;
            }
            Start::Automatic => self.allowed = supply.line_breaker_closed,
            Start::Direction => self.allowed = supply.direction_set,
            _ => {}
        }
        let on = self.allowed && self.allowed_locally;
        if on && !self.overloaded && !supply.pressure_lock && supply.high_voltage {
            if self.start_delay <= 0.0 {
                self.running = true;
            } else {
                self.start_delay -= dt;
            }
        } else {
            self.running = false;
            // the delay begins anew whenever it goes off
            self.start_delay = f64::from(starts.converter_delay);
        }
        if starts.converter_overload_relay == Start::Converter && !on && !supply.damaged {
            // such a relay is reset by switching the converter off
            self.overloaded = false;
        }
    }
}

/// The converter.
pub fn converter_check(turn: &mut Turn<'_, '_>, dt: f64) {
    // a carriage has no line breaker to ask
    let high_voltage = if turn.definition().power() > 1.0 {
        main_circuit_powered(turn)
    } else {
        trainset_high_voltage(turn) > 0.0
    };
    let Own {
        definition, state, ..
    } = turn.own();
    let supply = ConverterSupply {
        line_breaker_closed: state.traction.main.line_breaker.closed,
        low_voltage_24v: state.electrics.low_voltage.power_24v,
        direction_set: state.controllers.direction != 0,
        pressure_lock: state.electrics.pantograph_air.pressure_lock,
        high_voltage,
        damaged: state.body.faults.has(Faults::CONVERTER),
    };
    let starts = &definition.fiz.control.starts;
    state.electrics.converter.update(starts, supply, dt);
}

/// [`crate::VehicleCommand::ConverterSwitch`]. A converter which starts by itself ignores it.
pub fn converter_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let converter = &mut state.electrics.converter;
    let before = converter.allowed;
    if definition.fiz.control.starts.converter == Start::Manual {
        converter.allowed = on;
    }
    notify(turn, scope, WireCommand::ConverterSwitch, f64::from(u8::from(on)));
    Ok(turn.state().electrics.converter.allowed != before)
}
