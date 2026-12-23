// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (UpdatePantVolume, PantographAirSupplyNow, PantPressureSwitchCheck, PantPressureSwitchTrip), physics/components/pantographs.h (PantographAir)
//! The air of the pantographs: their reservoir, the small compressor which fills it, and the pressure switch.

use rsz_core::End;
use rsz_vehicle_def::fiz::{Start, Starts, TrainKind};

use super::converter::converter_switch;
use super::main_switch::main_switch;
use super::sources::genset_selected;
use super::state::PantographAir;
use super::train_line::trainset_high_voltage;
use crate::definition::VehicleDefinition;
use crate::fleet::{Own, Turn};
use crate::numbers::{max, min};
use crate::state::VehicleState;
use crate::types::Scope;

/// The pressure under which a small compressor with an automatic start begins \[bar\].
const COMPRESSOR_ON: f64 = 4.2;
/// The pressure at which it stops \[bar\].
const COMPRESSOR_OFF: f64 = 4.8;
/// The pressure from which the pressure switch is armed \[bar\].
const SWITCH_ARMED: f64 = 4.6;
/// What the small compressor of a multiple unit gives, and that of another vehicle \[m3/s\] of the model.
const FLOW_OF_UNIT: f64 = 0.003;
const FLOW: f64 = 0.005;
/// What leaks out \[m3/s\] of the model.
const LEAK: f64 = 0.0003;
/// The volume under which nothing leaks out.
const EMPTY: f64 = 0.1;

/// What the air of the pantographs depends on in the step (`PantographAirSupply`).
#[derive(Clone, Copy, Debug, Default)]
struct PantographAirSupply {
    /// A pantograph is up or goes up.
    any_active: bool,
    low_voltage: bool,
    /// The vehicle takes its power through pantographs, so they have air of their own.
    collectors: bool,
    multiple_unit: bool,
    /// Of the main pipe \[bar\].
    main_reservoir: f64,
    /// What the gauge shows on a vehicle without pantographs \[bar\].
    control_reservoir: f64,
    max_pressure: f64,
    /// Under which the pressure switch trips \[bar\].
    min_pressure: f64,
}

impl PantographAirSupply {
    /// `PantographAirSupplyNow`
    fn now(definition: &VehicleDefinition, state: &VehicleState) -> Self {
        let electrics = &state.electrics;
        let collector = definition.fiz.power.engine.collector();
        Self {
            any_active: End::BOTH.iter().any(|end| electrics.pantographs[*end].active),
            low_voltage: electrics.low_voltage.is_available(),
            collectors: definition
                .collector()
                .is_some_and(|collector| collector.count > 0),
            multiple_unit: definition.train_kind() == TrainKind::Emu,
            main_reservoir: state.air.main_pipe.pressure,
            control_reservoir: state.air.brakes.control_reservoir_pressure,
            max_pressure: collector.map_or(0.0, |collector| collector.max_pressure),
            min_pressure: collector.map_or(0.0, |collector| collector.min_pressure),
        }
    }
}

impl PantographAir {
    /// The air in the step. Returns whether the pressure switch tripped (`Update`).
    fn update(&mut self, starts: &Starts, supply: PantographAirSupply, dt: f64) -> bool {
        let automatic = matches!(starts.pantograph_compressor, Start::Automatic | Start::Mixed);
        self.compressor_running |= self.pressure < COMPRESSOR_ON && supply.any_active && automatic;
        self.compressor_running &= supply.low_voltage;

        if !supply.collectors {
            // the gauge of the SM42 and the SM31 shows it
            self.pressure = supply.control_reservoir;
            return false;
        }
        let joined = if starts.pantograph_auto_valve {
            self.pressure < supply.main_reservoir
        } else {
            self.connected_to_main
        };
        if joined {
            // the small compressor doesn't fill the main reservoir
            self.pressure = min(max(supply.main_reservoir, 0.0), supply.max_pressure);
            // for when the cock is closed
            self.volume = (self.pressure + 1.0) * 0.1;
        } else {
            if self.compressor_running {
                let flow = if supply.multiple_unit { FLOW_OF_UNIT } else { FLOW };
                self.volume +=
                    dt * flow / max(1.0, self.pressure) * (0.45 - (0.1 / self.volume / 10.0 - 0.1)) / 0.45;
            }
            self.pressure = min(max(10.0 * self.volume - 1.0, 0.0), supply.max_pressure);
        }
        if !self.compressor_running && self.volume > EMPTY {
            self.volume -= dt * LEAK * max(1.0, self.pressure * 0.5);
        }
        self.update_pressure_switch(supply)
    }

    /// The pressure switch: it trips once by a low pressure, and then the lock of a multiple unit is set. Returns whether it
    /// tripped (`UpdatePressureSwitch`).
    fn update_pressure_switch(&mut self, supply: PantographAirSupply) -> bool {
        if self.pressure < supply.min_pressure {
            if !self.pressure_switch {
                return false;
            }
            if supply.multiple_unit {
                self.pressure_lock = true;
            }
            self.pressure_switch = false;
            return true;
        }
        if self.pressure >= SWITCH_ARMED {
            // without the low voltage it stays as it is: it isn't to trip in a vehicle which only stands there
            if supply.low_voltage {
                self.pressure_switch = true;
                self.pressure_lock = false;
            }
            if self.pressure >= COMPRESSOR_OFF {
                self.compressor_running = false;
            }
        }
        false
    }
}

/// The air of the pantographs.
pub fn update_pantograph_volume(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let supply = PantographAirSupply::now(definition, state);
    let air = &mut state.electrics.pantograph_air;
    if air.update(&definition.fiz.control.starts, supply, dt) {
        trip(turn);
    }
}

/// The pressure switch of the pantographs by itself, without the rest of a step (`PantPressureSwitchCheck`).
pub fn pantograph_pressure_switch_check(turn: &mut Turn<'_, '_>) {
    let Own {
        definition, state, ..
    } = turn.own();
    let supply = PantographAirSupply::now(definition, state);
    if state.electrics.pantograph_air.update_pressure_switch(supply) {
        trip(turn);
    }
}

/// The pressure switch tripped (`PantPressureSwitchTrip`): the line breaker opens, unless the voltage comes from elsewhere. A
/// multiple unit has its converters switched off instead.
fn trip(turn: &mut Turn<'_, '_>) {
    if turn.definition().train_kind() == TrainKind::Emu {
        let _ = converter_switch(turn, false, Scope::Unit);
        return;
    }
    let collector = turn.definition().fiz.power.engine.collector();
    let least = collector.map_or(0.0, |collector| collector.min_voltage);
    if trainset_high_voltage(turn) < least && !genset_selected(turn.state()) {
        let _ = main_switch(turn, false, Scope::Local);
    }
}
