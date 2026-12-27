// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/auxiliarycommands.cpp
//! The pumps, the water heater, the generator set, the converter, the compressor and the blowers.

use rsz_core::End;
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::electrics::sources::genset_selected;
use rsz_physics::types::{Relays, Scope, TractionMode};
use rsz_vehicle_def::cab::{Control, ControlType};
use rsz_vehicle_def::fiz::{CompressorSupply, Start};

use crate::cab::CabInput;
use crate::gauge::Gauge;
use crate::work::{Work, on};

const ALL: Scope = Scope::Consist;

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    let phase = input.phase;
    let diesel = &work.controlled().diesel;
    match input.command {
        C::FuelPumpToggle | C::FuelPumpEnable | C::FuelPumpDisable => {
            let wanted = match input.command {
                C::FuelPumpEnable => Some(true),
                C::FuelPumpDisable => Some(false),
                _ => None,
            };
            pump(work, phase, Pump::Fuel, wanted);
        }
        C::OilPumpToggle | C::OilPumpEnable | C::OilPumpDisable => {
            let wanted = match input.command {
                C::OilPumpEnable => Some(true),
                C::OilPumpDisable => Some(false),
                _ => None,
            };
            pump(work, phase, Pump::Oil, wanted);
        }
        C::WaterPumpToggle | C::WaterPumpEnable | C::WaterPumpDisable => {
            let wanted = match input.command {
                C::WaterPumpEnable => Some(true),
                C::WaterPumpDisable => Some(false),
                _ => None,
            };
            pump(work, phase, Pump::Water, wanted);
        }
        C::OilFuelPumpToggle => oil_and_fuel(work, phase),
        C::TractionModeToggle | C::TractionModeCatenary | C::TractionModeGenset => {
            if input.is_press() {
                let genset = match input.command {
                    C::TractionModeCatenary => false,
                    C::TractionModeGenset => true,
                    _ => !genset_selected(work.controlled()),
                };
                let mode = if genset {
                    TractionMode::Genset
                } else {
                    TractionMode::Catenary
                };
                work.tell_controlled(V::TractionModeSwitch { mode, scope: ALL });
                // refused with the line breaker closed: then the switch doesn't move
                if genset_selected(work.controlled()) == genset {
                    work.switch(Control::TractionModeSwitch, on(genset));
                }
            }
        }
        C::GensetToggle => {
            // a push button has no off position
            if work.is_plain_push(Control::GensetSwitch) {
                genset(work, phase, true);
            } else if input.is_press() {
                let enabled = work.controlled().electrics.genset.enabled;
                genset(work, phase, !enabled);
            }
        }
        C::GensetEnable => genset(work, phase, true),
        C::GensetDisable => genset(work, phase, false),
        C::WaterPumpBreakerToggle | C::WaterPumpBreakerClose | C::WaterPumpBreakerOpen => {
            let state = diesel.water_pump_breaker;
            let wanted = match input.command {
                C::WaterPumpBreakerClose => true,
                C::WaterPumpBreakerOpen => false,
                _ => !state,
            };
            let command = V::WaterPumpBreakerSwitch {
                on: wanted,
                scope: ALL,
            };
            two_state(
                work,
                phase,
                Control::WaterPumpBreakerSwitch,
                state,
                wanted,
                command,
            );
        }
        C::WaterHeaterBreakerToggle | C::WaterHeaterBreakerClose | C::WaterHeaterBreakerOpen => {
            let state = diesel.water_heater.breaker;
            let wanted = match input.command {
                C::WaterHeaterBreakerClose => true,
                C::WaterHeaterBreakerOpen => false,
                _ => !state,
            };
            let command = V::WaterHeaterBreakerSwitch {
                on: wanted,
                scope: ALL,
            };
            two_state(
                work,
                phase,
                Control::WaterHeaterBreakerSwitch,
                state,
                wanted,
                command,
            );
        }
        C::WaterHeaterToggle | C::WaterHeaterEnable | C::WaterHeaterDisable => {
            let state = diesel.water_heater.enabled;
            let wanted = match input.command {
                C::WaterHeaterEnable => true,
                C::WaterHeaterDisable => false,
                _ => !state,
            };
            let command = V::WaterHeaterSwitch {
                on: wanted,
                scope: ALL,
            };
            two_state(work, phase, Control::WaterHeaterSwitch, state, wanted, command);
        }
        C::WaterCircuitsLinkToggle | C::WaterCircuitsLinkEnable | C::WaterCircuitsLinkDisable => {
            let state = diesel.water_circuits_link;
            let wanted = match input.command {
                C::WaterCircuitsLinkEnable => true,
                C::WaterCircuitsLinkDisable => false,
                _ => !state,
            };
            let command = V::WaterCircuitsLinkSwitch {
                on: wanted,
                scope: ALL,
            };
            two_state(
                work,
                phase,
                Control::WaterCircuitsLinkSwitch,
                state,
                wanted,
                command,
            );
        }
        C::ConverterToggle => match phase {
            Phase::Press => {
                let turn_on = if has_impulse_converter(work) {
                    let overloaded = work.cab.consist.converter_overloaded;
                    !work.occupied().electrics.low_voltage.power_110v && !overloaded
                } else {
                    work.gauge(Control::ConverterSwitch).map_or(0.0, Gauge::value) < 0.5
                };
                converter(work, phase, turn_on);
            }
            Phase::Release => converter(work, phase, true),
            Phase::Repeat => {}
        },
        C::ConverterEnable => converter(work, phase, true),
        C::ConverterDisable => converter(work, phase, false),
        C::ConverterToggleLocal => converter_local(work, phase),
        C::ConverterOverloadRelayReset => {
            if phase != Phase::Repeat {
                work.switch(Control::ConverterFuseButton, on(input.is_press()));
            }
            if input.is_press() {
                work.tell_controlled(V::RelayReset {
                    relays: Relays::CONVERTER_PRIMARY,
                    scope: ALL,
                });
            }
        }
        C::CompressorToggle | C::CompressorEnable | C::CompressorDisable => {
            if input.is_press() {
                let turn_on = match input.command {
                    C::CompressorEnable => true,
                    C::CompressorDisable => false,
                    _ => !work.cab.consist.compressor_enabled,
                };
                compressor(work, turn_on);
            }
        }
        C::CompressorToggleLocal => {
            if input.is_press()
                && !goes_with_converter(work.occupied_kind().fiz.air.compressor.supply)
                && work.is_present(Control::CompressorLocalSwitch)
            {
                let turn_on = !work.occupied().air.supply.compressor.allowed_locally;
                work.switch(Control::CompressorLocalSwitch, on(turn_on));
                work.tell_occupied(V::CompressorLocalSwitch { on: turn_on });
            }
        }
        C::CompressorPresetActivateNext => compressor_preset_next(work, phase),
        C::CompressorPresetActivatePrevious => {
            let compressor = &work.occupied_kind().fiz.air.compressor;
            let (count, wraps) = (compressor.preset_positions, compressor.presets_wrap);
            let now = work.occupied().air.supply.compressor.preset;
            // one which springs back only goes between the default and the one after it
            let can_step =
                count != 0 && !work.is_plain_push(Control::CompressorListSwitch) && (now > 1 || wraps);
            if input.is_press() && can_step {
                set_compressor_preset(work, if now > 1 { now - 1 } else { count }, false);
            }
        }
        C::CompressorPresetActivateDefault => {
            let compressor = &work.occupied_kind().fiz.air.compressor;
            let (count, default) = (compressor.preset_positions, compressor.default_preset);
            if input.is_press() && count != 0 {
                set_compressor_preset(work, default, false);
            }
        }
        C::MotorBlowersToggleFront => blower(work, phase, End::Front),
        C::MotorBlowersToggleRear => blower(work, phase, End::Rear),
        C::MotorBlowersDisableAll => blowers_off(work, phase),
        C::CoolingFansToggle if input.is_press() => {
            let forced = work.controlled().traction.resistor_fans_forced;
            work.tell_controlled(V::SetRVentForceOn { on: !forced });
        }
        _ => {}
    }
}

/// A switch which stays, of a device with one request.
fn two_state(work: &mut Work, phase: Phase, control: Control, state: bool, wanted: bool, command: V) {
    if phase != Phase::Press {
        return;
    }
    work.switch(control, on(wanted));
    if state != wanted {
        work.tell_controlled(command);
    }
}

/// A pump with a request to start and one to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pump {
    Fuel,
    Oil,
    Water,
}

impl Pump {
    fn control(self) -> Control {
        match self {
            Self::Fuel => Control::FuelPumpSwitch,
            Self::Oil => Control::OilPumpSwitch,
            Self::Water => Control::WaterPumpSwitch,
        }
    }

    fn start(self, on: bool) -> V {
        match self {
            Self::Fuel => V::FuelPumpSwitch { on, scope: ALL },
            Self::Oil => V::OilPumpSwitch { on, scope: ALL },
            Self::Water => V::WaterPumpSwitch { on, scope: ALL },
        }
    }

    fn stop(self, on: bool) -> V {
        match self {
            Self::Fuel => V::FuelPumpSwitchOff { on, scope: ALL },
            Self::Oil => V::OilPumpSwitchOff { on, scope: ALL },
            Self::Water => V::WaterPumpSwitchOff { on, scope: ALL },
        }
    }

    fn is_enabled(self, work: &Work) -> bool {
        let diesel = &work.controlled().diesel;
        match self {
            Self::Fuel => diesel.fuel_pump.enabled,
            Self::Oil => diesel.oil_pump.enabled,
            Self::Water => diesel.water_pump.enabled,
        }
    }
}

/// `wanted` is none for the key which switches it over.
fn pump(work: &mut Work, phase: Phase, pump: Pump, wanted: Option<bool>) {
    let control = pump.control();
    if work.is_plain_push(control) {
        // it only starts it, as long as it is held; there is no such button to stop it
        if wanted != Some(false) && phase != Phase::Repeat {
            let pressed = phase == Phase::Press;
            work.switch(control, on(pressed));
            work.tell_controlled(pump.start(pressed));
        }
        return;
    }
    if phase == Phase::Press {
        let turn_on = wanted.unwrap_or_else(|| !pump.is_enabled(work));
        work.switch(control, on(turn_on));
        work.tell_controlled(pump.start(turn_on));
        work.tell_controlled(pump.stop(!turn_on));
    }
}

/// Whether the pumps the joint switch works, those which don't start by themselves, are all switched on (`OilFuelPumpsEnabled`).
pub(crate) fn are_oil_and_fuel_on(work: &Work) -> bool {
    let starts = &work.controlled_kind().fiz.control.starts;
    let (has_fuel, has_oil) = (
        starts.fuel_pump != Start::Automatic,
        starts.oil_pump != Start::Automatic,
    );
    (has_fuel || has_oil)
        && (!has_fuel || Pump::Fuel.is_enabled(work))
        && (!has_oil || Pump::Oil.is_enabled(work))
}

fn oil_and_fuel(work: &mut Work, phase: Phase) {
    if phase == Phase::Repeat {
        return;
    }
    let control = Control::OilFuelPumpSwitch;
    if work.is_plain_push(control) {
        let pressed = phase == Phase::Press;
        work.switch(control, on(pressed));
        for pump in [Pump::Fuel, Pump::Oil] {
            work.tell_controlled(pump.start(pressed));
        }
    } else if phase == Phase::Press {
        let turn_on = !are_oil_and_fuel_on(work);
        work.switch(control, on(turn_on));
        for pump in [Pump::Fuel, Pump::Oil] {
            work.tell_controlled(pump.start(turn_on));
            work.tell_controlled(pump.stop(!turn_on));
        }
    }
}

/// The request to start the generator set, or to stop it: a switch which stays, or buttons which keep the request.
fn genset(work: &mut Work, phase: Phase, start: bool) {
    let button = if start {
        Control::GensetOnButton
    } else {
        Control::GensetOffButton
    };
    let has_button = work.is_present(button);
    // only the controls the cab has make a sound, but a cab with none of them makes one all the same
    let moves_switch = work.is_present(Control::GensetSwitch) || !has_button;
    let springs = work.is_plain_push(Control::GensetSwitch);
    match phase {
        Phase::Release => {
            if has_button {
                work.switch(button, 0.0);
            }
            if start && moves_switch && springs {
                work.switch(Control::GensetSwitch, 0.0);
            }
        }
        Phase::Press => {
            if has_button {
                work.switch(button, 1.0);
            }
            work.tell_controlled(V::GensetSwitch {
                on: start,
                scope: ALL,
            });
            // one which starts by itself ignores it: then the switch doesn't move
            let follows = work.controlled().electrics.genset.enabled == start;
            if moves_switch
                && if start {
                    follows || springs
                } else {
                    follows && !springs
                }
            {
                work.switch(Control::GensetSwitch, on(start));
            }
        }
        Phase::Repeat => {}
    }
}

/// The switch of the converter springs back.
pub(crate) fn has_impulse_converter(work: &Work) -> bool {
    work.occupied_kind().fiz.control.switches.converter == "impulse"
}

fn converter(work: &mut Work, phase: Phase, turn_on: bool) {
    let impulse = has_impulse_converter(work);
    match phase {
        Phase::Press => {
            work.switch(Control::ConverterSwitch, on(turn_on));
            if !turn_on && work.is_present(Control::ConverterOffSwitch) {
                work.switch(Control::ConverterOffSwitch, 1.0);
            }
            // a button does nothing with the line breaker open
            let has_power = !impulse || work.controlled().traction.main.line_breaker.closed;
            if !turn_on || has_power {
                work.tell_occupied(V::ConverterSwitch {
                    on: turn_on,
                    scope: ALL,
                });
            }
        }
        Phase::Release => {
            if impulse {
                work.switch(Control::ConverterSwitch, 0.0);
            }
            // the original leaves it pressed for good beside a switch which stays where it is put
            work.switch(Control::ConverterOffSwitch, 0.0);
        }
        _ => {}
    }
}

fn converter_local(work: &mut Work, phase: Phase) {
    let is_automatic = work.occupied_kind().fiz.control.starts.converter == Start::Automatic;
    if phase != Phase::Press || is_automatic || !work.is_present(Control::ConverterLocalSwitch) {
        return;
    }
    let shown = work
        .gauge(Control::ConverterLocalSwitch)
        .map_or(0.0, Gauge::value);
    let turn_on = !work.occupied().electrics.converter.allowed_locally && shown < 0.5;
    work.switch(Control::ConverterLocalSwitch, on(turn_on));
    work.tell_occupied(V::ConverterLocalSwitch { on: turn_on });
}

/// The compressor works whenever the converter does, its switch can't stop it.
fn goes_with_converter(supply: CompressorSupply) -> bool {
    !matches!(
        supply,
        CompressorSupply::ConverterManual | CompressorSupply::MainCircuit
    )
}

fn compressor(work: &mut Work, turn_on: bool) {
    if !turn_on && goes_with_converter(work.controlled_kind().fiz.air.compressor.supply) {
        return;
    }
    work.switch(Control::CompressorSwitch, on(turn_on));
    work.tell_occupied(V::CompressorSwitch {
        on: turn_on,
        scope: ALL,
    });
}

/// `is_heard` tells that a click is heard also in a cab without the switch.
fn set_compressor_preset(work: &mut Work, preset: i32, is_heard: bool) {
    work.tell_occupied(V::ChangeCompressorPreset {
        change: preset,
        scope: ALL,
    });
    let position = work.occupied().air.supply.compressor.preset - 1;
    if is_heard || work.is_present(Control::CompressorListSwitch) {
        work.switch(Control::CompressorListSwitch, position as f32);
    }
}

fn compressor_preset_next(work: &mut Work, phase: Phase) {
    let compressor = &work.occupied_kind().fiz.air.compressor;
    let (count, default, wraps) = (
        compressor.preset_positions,
        compressor.default_preset,
        compressor.presets_wrap,
    );
    if count == 0 || phase == Phase::Repeat {
        return;
    }
    if work.is_plain_push(Control::CompressorListSwitch) {
        if count > default {
            let preset = if phase == Phase::Press {
                default.saturating_add(1)
            } else {
                default
            };
            set_compressor_preset(work, preset, true);
        }
        return;
    }
    let now = work.occupied().air.supply.compressor.preset;
    if phase == Phase::Press && (now < count || wraps) {
        set_compressor_preset(work, if now < count { now + 1 } else { 1 }, true);
    }
}

fn blower(work: &mut Work, phase: Phase, end: End) {
    let control = match end {
        End::Front => Control::MotorBlowersFrontSwitch,
        End::Rear => Control::MotorBlowersRearSwitch,
    };
    let start = |on| V::MotorBlowersSwitch { on, end, scope: ALL };
    if work.is_plain_push(control) {
        if phase != Phase::Repeat {
            let pressed = phase == Phase::Press;
            work.switch(control, on(pressed));
            work.tell_controlled(start(pressed));
        }
    } else if phase == Phase::Press {
        let turn_on = !work.controlled().traction.blowers[end].enabled;
        work.switch(control, on(turn_on));
        work.tell_controlled(start(turn_on));
        work.tell_controlled(V::MotorBlowersSwitchOff {
            on: !turn_on,
            end,
            scope: ALL,
        });
    }
}

fn blowers_off(work: &mut Work, phase: Phase) {
    let control = Control::MotorBlowersAllOffSwitch;
    let is_button = work
        .gauge(control)
        .is_some_and(|gauge| gauge.kind() == ControlType::Push);
    let stop = match phase {
        Phase::Press if is_button => true,
        Phase::Release if is_button => false,
        // it stays: over to its other position
        Phase::Press => work.target(control) < 0.5,
        _ => return,
    };
    for end in End::BOTH {
        work.tell_controlled(V::MotorBlowersSwitchOff {
            on: stop,
            end,
            scope: ALL,
        });
    }
    work.switch(control, on(stop));
}
