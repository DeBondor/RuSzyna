// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (LowVoltagePowerCheck, UpdateBatteryVoltage, BatteryDrain, BatteryDrainCharged, BatteryDrainLow, BatteryDrainSwitchedOff, BatterySwitch), physics/components/lowvoltage.h (LowVoltageSupply), physics/components/maincircuit.h (ProtectionRelays::UpdateGround)
//! The battery: what drains and charges it, its switch, and what goes off without it.

use rsz_core::End;
use rsz_vehicle_def::fiz::{EngineKind, Start};

use super::main_switch::main_switch;
use super::state::LowVoltage;
use crate::commands::CommandResult;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::wire::WireCommand;
use crate::definition::VehicleDefinition;
use crate::event::Event;
use crate::fleet::{Own, Turn};
use crate::state::VehicleState;
use crate::types::{LampSet, Scope};

/// How many times lower than its nominal voltage the battery is once it counts as run down.
const RUN_DOWN: f64 = 1.22;
/// How many times lower it is once the line breaker doesn't hold any more.
const TOO_LOW: f64 = 1.57;
/// The least voltage of a battery \[V\].
const EMPTY: f64 = 0.01;
/// The lamps which draw current: all but the boards of the end of the train.
const LAMPS: LampSet = LampSet(63);

impl LowVoltage {
    /// Whether the 24 V or the 110 V circuits have their voltage (`IsAvailable`).
    pub fn is_available(&self) -> bool {
        self.power_24v || self.power_110v
    }

    /// Takes so many volts off the battery. Returns whether it is too low for the line breaker to hold. It neither goes over
    /// its nominal voltage nor down to nothing (`DrainBattery`).
    fn drain(&mut self, nominal: f64, volts: f64) -> bool {
        self.battery_voltage -= volts;
        // before the limits below, as in the original
        let too_low = nominal / self.battery_voltage > TOO_LOW;
        if self.battery_voltage > nominal {
            self.battery_voltage = nominal;
        }
        if self.battery_voltage < EMPTY {
            self.battery_voltage = EMPTY;
        }
        too_low
    }
}

/// The voltage of a full battery \[V\], which the original keeps in single precision (`nominalBatteryVoltage`).
pub fn nominal_battery_voltage(definition: &VehicleDefinition) -> f64 {
    f64::from(definition.fiz.power.battery_voltage as f32)
}

/// The ground relay of the vehicles with series motors drops without the low voltage. One which isn't reset by hand comes
/// back with it.
pub fn low_voltage_power_check(turn: &mut Turn<'_, '_>, _dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    if definition.engine() != EngineKind::ElectricSeriesMotor {
        return;
    }
    let powered = state.electrics.low_voltage.is_available();
    let relays = &mut state.traction.main.relays;
    relays.ground_holds &= powered;
    if definition.fiz.control.starts.ground_relay != Start::Manual {
        relays.ground_holds |= powered;
    }
}

/// The battery is drained and charged. One run down too far opens the line breaker.
pub fn update_battery_voltage(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let nominal = nominal_battery_voltage(definition);
    let engine = definition.engine();
    let by_diesel = matches!(engine, EngineKind::DieselEngine | EngineKind::WheelsDriven);
    if !(state.electrics.low_voltage.battery_voltage > 0.0 && !by_diesel && nominal > 0.0) {
        // the original knows no other way for these
        state.electrics.low_voltage.battery_voltage = nominal;
        return;
    }
    // the converter of another vehicle of a unit charges it too, and so does the generator of a diesel-electric
    let charged = state.electrics.low_voltage.power_110v
        || (engine == EngineKind::DieselElectric && state.traction.main.line_breaker.closed);
    let volts = battery_drain(state, nominal, dt, charged);
    // what stands for the breaker of a steam locomotive is a valve, which no battery holds
    let holds_breaker = definition.steam.is_none();
    if state.electrics.low_voltage.drain(nominal, volts)
        && holds_breaker
        && main_switch(turn, false, Scope::Consist) == Ok(true)
    {
        turn.emit(Event::OutOfTheOrdinary);
    }
}

/// How much the voltage of the battery falls in the time, below 0 if it rises \[V\].
fn battery_drain(state: &VehicleState, nominal: f64, dt: f64, charged: bool) -> f64 {
    let electrics = &state.electrics;
    let given = |condition: bool, volts: f64| if condition { volts } else { 0.0 };
    let run_down = nominal / electrics.low_voltage.battery_voltage >= RUN_DOWN;
    let closed = state.traction.main.line_breaker.closed;
    let front = electrics.lights.lit[End::Front].any(LAMPS);
    let rear = electrics.lights.lit[End::Rear].any(LAMPS);
    let parts = if !electrics.low_voltage.battery_on {
        [
            // the voltage of a battery switched off drops at once to that of a run down one, and very slowly from there
            given(!run_down, dt * 50.0),
            dt * 0.000_001,
            dt * 0.000_001,
            dt * 0.000_001,
            dt * 0.000_001,
        ]
    } else if run_down {
        [
            given(electrics.pantograph_air.compressor_running, dt * 0.0046),
            given(charged, -(dt * 50.0)),
            given(closed, dt * 0.001),
            given(front, dt * 0.003),
            given(rear, dt * 0.001),
        ]
    } else {
        [
            given(!charged, dt * 2.0),
            given(charged, -(dt * 2.0)),
            given(closed, dt * 0.05),
            given(front, dt * 0.003),
            given(rear, dt * 0.001),
        ]
    };
    let [first, rest @ ..] = parts;
    rest.iter().fold(first, |sum, part| sum + part)
}

/// [`crate::VehicleCommand::BatterySwitch`]. The battery of a vehicle prepared for hauling stays off. The command goes both
/// ways along the train, as it needs no active cab.
pub fn battery_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    if state.cab.pullee_mode && on {
        return Ok(false);
    }
    let low_voltage = &mut state.electrics.low_voltage;
    let before = low_voltage.battery_on;
    if definition.fiz.control.starts.battery == Start::Manual {
        low_voltage.battery_on = on;
    }
    if let Some(couplings) = scope.couplings() {
        let value = f64::from(u8::from(on));
        for direction in [1.0, -1.0] {
            send_ctrl_to_next(turn, WireCommand::BatterySwitch, value, direction, couplings);
        }
    }
    Ok(turn.state().electrics.low_voltage.battery_on != before)
}
