// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp, physics/components/lowvoltage.h, physics/components/pantographs.h
//! The battery, the converter, the pantographs, the generator set, the lights and the heating, and the power which goes
//! along the train. **Part B.**
//!
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `electrics.cpp`: battery | `UpdateBatteryVoltage`, `BatteryDrain*`, `LowVoltagePowerCheck`, `BatterySwitch`; `DrainBattery` of `lowvoltage.h` |
//! | `electrics.cpp`: pantographs | `UpdatePantVolume`, `PantographAirSupplyNow`, `PantPressureSwitchCheck`, `PantPressureSwitchTrip`, `PantographsCheck`, `Operate*`, `DropAllPantographs`; `pantographs.h` |
//! | `electrics.cpp`: main circuit | `MainsCheck`, `MainSwitch`, `MainSwitch_`, `MainSwitchCheck`, `ConverterCheck`, `ConverterSwitch`, `MainCircuitPowered`, the voltages of the sources |
//! | `electrics.cpp`: the train | `PowerCouplersCheck`, `PowerCouplersVoltage`, `PowerCouplersCurrent`, `LocalPowerVoltage`, `GetTrainsetVoltage`, `GetTrainsetHighVoltage`, `CatenaryCurrent` |
//! | `electrics.cpp`: the rest | `HeatingCheck`, `HeatingSwitch`, `HeatingSwitch_`, `GensetCheck`, `GensetSwitch`, `GensetFuel`, `LightsCheck`, the lights of the compartments, the dimmer, `LightsPresetCabLight`, `WiperSupplyNow` |
//!
//! A neighbour is read through [`crate::fleet::Turn::coupled`]: `ConnectedPowerCoupling` of the original is the coupler which
//! faces this vehicle ([`crate::fleet::Shown::coupler`]), and what goes through it to the next one is on its far end.

pub mod state;

use rsz_core::End;
use rsz_vehicle_def::fiz::Couplings;

use crate::definition::VehicleDefinition;
use crate::types::{Operation, Scope};
use crate::unported::unported;
use state::{ElectricState, LowVoltage};

/// The electric equipment of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition) -> ElectricState {
    let fiz = &definition.fiz;
    let mut state = ElectricState::default();
    state.low_voltage.battery_voltage = fiz.power.battery_voltage;
    state.genset.fuel_level = fiz
        .power
        .genset
        .as_ref()
        .map_or(0.0, |genset| genset.fuel_capacity);
    if fiz.lights.preset_positions > 0 {
        state.lights.position = fiz.lights.default_preset;
    }
    // Behind a dimmer switch of its own (`ModernDimmer`) the vehicle starts at the first position; its cab sets the default
    // one when the driver comes in.
    if !fiz.control.switches.modern_dimmer {
        state.lights.dimmer = fiz.lights.default_dimmer;
    }
    state
}

/// The low voltage circuits after the step (`LowVoltageSupply::SetSupply`): the 24 V one by its voltage \[V\], the 110 V one as
/// given.
pub fn set_supply(low_voltage: &mut LowVoltage, volts_24: f64, available_110: bool) {
    low_voltage.voltage_24v = volts_24;
    low_voltage.power_24v = volts_24 > 0.0;
    low_voltage.power_110v = available_110;
}

unported! {
    steps {
        /// The battery and the converter as sources of the low voltage circuits.
        "electrics.cpp: LowVoltagePowerCheck" fn low_voltage_power_check(dt: f64) -> () = ();
        /// The pantographs go up and down with their valves and their air, and take the voltage.
        "electrics.cpp: PantographsCheck" fn pantographs_check(dt: f64) -> () = ();
        /// The generator set of a dual-mode vehicle.
        "electrics.cpp: GensetCheck" fn genset_check(dt: f64) -> () = ();
        /// The line breaker with everything which opens it.
        "electrics.cpp: MainsCheck" fn mains_check(dt: f64) -> () = ();
        /// The converter.
        "electrics.cpp: ConverterCheck" fn converter_check(dt: f64) -> () = ();
        /// The heating of the train.
        "electrics.cpp: HeatingCheck" fn heating_check(dt: f64) -> () = ();
        /// The lights of the compartments.
        "electrics.cpp: LightsCheck" fn lights_check(dt: f64) -> () = ();
        /// The battery is drained and charged.
        "electrics.cpp: UpdateBatteryVoltage" fn update_battery_voltage(dt: f64) -> () = ();
        /// The air of the pantographs.
        "electrics.cpp: UpdatePantVolume" fn update_pantograph_volume(dt: f64) -> () = ();
        /// The voltage and the current of one kind of a cable go through the couplers of this vehicle. Called for the high
        /// voltage, 110 V and 24 V.
        "electrics.cpp: PowerCouplersCheck" fn power_couplers_check(kind: Couplings) -> () = ();
        /// The voltage the train gives through these cables \[V\].
        "electrics.cpp: GetTrainsetVoltage" fn trainset_voltage(kinds: Couplings) -> f64 = 0.0;
        /// The voltage the train gives through the cables of the high voltage and of the heating \[V\].
        "electrics.cpp: GetTrainsetHighVoltage" fn trainset_high_voltage() -> f64 = 0.0;
        /// The voltage of the source of the engine \[V\].
        "electrics.cpp: EnginePowerSourceVoltage" fn engine_source_voltage() -> f64 = 0.0;
        /// The voltage the traction gets, from the line or from the generator set \[V\].
        "electrics.cpp: TractionSupplyVoltage" fn traction_supply_voltage() -> f64 = 0.0;
        /// The least voltage the traction works at \[V\].
        "electrics.cpp: TractionSupplyMinVoltage" fn traction_supply_min_voltage() -> f64 = 0.0;
        /// The most power the generator set leaves for the traction \[kW\].
        "electrics.cpp: GensetTractionPowerLimit" fn genset_traction_power_limit() -> f64 = 0.0;
        /// The main circuit has its voltage behind the line breaker.
        "electrics.cpp: MainCircuitPowered" fn main_circuit_powered() -> bool = false;
        /// The line breaker of this vehicle, by itself or by the control cable.
        "electrics.cpp: MainSwitch_" fn main_switch_local(on: bool) -> () = ();
        /// The heating of this vehicle, by the control cable.
        "electrics.cpp: HeatingSwitch_" fn heating_switch_local(on: bool) -> () = ();
    }
    commands {
        /// [`crate::VehicleCommand::BatterySwitch`].
        "electrics.cpp: BatterySwitch" fn battery_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::MainSwitch`].
        "electrics.cpp: MainSwitch" fn main_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::ConverterSwitch`].
        "electrics.cpp: ConverterSwitch" fn converter_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::HeatingSwitch`].
        "electrics.cpp: HeatingSwitch" fn heating_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::GensetSwitch`].
        "electrics.cpp: GensetSwitch" fn genset_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::GensetFuel`].
        "electrics.cpp: GensetFuel" fn genset_fuel(litres: f64);
        /// [`crate::VehicleCommand::OperatePantographValve`].
        "electrics.cpp: OperatePantographValve" fn operate_pantograph_valve(end: End, operation: Operation, scope: Scope);
        /// [`crate::VehicleCommand::OperatePantographsValve`].
        "electrics.cpp: OperatePantographsValve" fn operate_pantographs_valve(operation: Operation, scope: Scope);
        /// [`crate::VehicleCommand::DropAllPantographs`].
        "electrics.cpp: DropAllPantographs" fn drop_all_pantographs(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::CompartmentLightsSwitch`].
        "electrics.cpp: CompartmentLightsSwitch" fn compartment_lights_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::CompartmentLightsSwitchOff`].
        "electrics.cpp: CompartmentLightsSwitchOff" fn compartment_lights_switch_off(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::StepDimmerPosition`].
        "electrics.cpp: stepDimmerPosition" fn step_dimmer_position(step: i32);
    }
}
