// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h, physics/components/lowvoltage.h, physics/components/pantographs.h, physics/components/maincircuit.h (PowerConverter), physics/components/devices.h
//! The battery, the converter, the pantographs, the generator set, the lights and the heating: what they keep from step to
//! step.

use rsz_core::ByEnd;
use serde::{Deserialize, Serialize};

use crate::types::state_macro::state;
use crate::types::{LampSet, TractionMode};

/// What holds the generator set of a dual-mode vehicle stopped (`genset_device::fault_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GensetFault {
    /// Nothing.
    #[default]
    None,
    /// Its tank ran dry.
    Fuel,
}

state! {
    /// The battery and the low voltage (`LowVoltageSupply`).
    pub struct LowVoltage {
        /// The battery is switched on.
        pub battery_on: bool,
        /// The voltage of the battery \[V\]; starts with that of the definition.
        pub battery_voltage: f64,
        /// The 110 V circuits have their voltage, by the converter of the vehicle or through the train.
        pub power_110v: bool,
        /// The 24 V circuits have their voltage.
        pub power_24v: bool,
        /// The voltage of the 24 V circuits \[V\].
        pub voltage_24v: f64,
    }

    /// The heating of the train (`TrainHeating`).
    pub struct Heating {
        /// It works.
        pub on: bool,
        /// Switched on.
        pub allowed: bool,
        /// The voltage of the generator of the heating, below 0 for an engine turning backwards \[V\]
        /// (`HeatingPowerSource.EngineGenerator.voltage`).
        pub generator_voltage: f64,
        /// Its revolutions \[1/s\] (`HeatingPowerSource.EngineGenerator.revolutions`).
        pub generator_revolutions: f64,
    }

    /// The converter (`PowerConverter`).
    pub struct PowerConverter {
        /// Switched on.
        pub allowed: bool,
        /// The switch on the vehicle itself is on (`allowLocal`).
        pub allowed_locally: bool = true,
        /// It works.
        pub running: bool,
        /// Its overload relay tripped.
        pub overloaded: bool,
        /// How long until it starts \[s\].
        pub start_delay: f64,
    }

    /// The valve of a pantograph, or of all of them (`basic_valve`).
    pub struct PantographValve {
        /// Asked to open.
        pub enabled: bool,
        /// Asked to close.
        pub disabled: bool,
        /// Open: air goes to the pantograph.
        pub active: bool,
    }

    /// A pantograph (`basic_pantograph`).
    pub struct Pantograph {
        /// Its valve.
        pub valve: PantographValve,
        /// It has the air to be up.
        pub active: bool,
        /// The voltage it takes from the wire \[V\].
        pub voltage: f64,
    }

    /// The air of the pantographs (`PantographAir`).
    pub struct PantographAir {
        /// The valve which lets the air to all the pantographs.
        pub valve: PantographValve,
        /// The volume of the air in their reservoir. It starts so that raised pantographs drop soon with the small
        /// compressor off.
        pub volume: f64 = 0.48,
        /// The pressure \[bar\].
        pub pressure: f64,
        /// The small compressor works.
        pub compressor_running: bool,
        /// The cock joins them to the main reservoir.
        pub connected_to_main: bool = true,
        /// The pressure switch is armed.
        pub pressure_switch: bool,
        /// The pressure lock keeps the main circuit open.
        pub pressure_lock: bool,
    }

    /// The pantographs together (`PantographCircuit`).
    pub struct PantographCircuit {
        /// The voltage of the wire at the pantographs of each end \[V\]. Taken from the input of the frame.
        pub voltage: ByEnd<f64>,
        /// The voltage the vehicle gets, the gaps of the wire bridged for a moment \[V\] (`SupplyVoltage`).
        pub supply_voltage: f64,
        /// How long there has been no voltage \[s\] (`NoVoltTime`).
        pub no_voltage_time: f64,
        /// The front and the rear pantograph change places for the scenery, which put a vehicle down turned round
        /// (`DoubleTr` of -1).
        pub turned_round: bool,
        /// All of them are to go down (`AllDown`).
        pub all_down: bool,
        /// The preset chosen in each cab (`presets.second`).
        pub presets: ByEnd<i32>,
    }

    /// The generator set of a dual-mode vehicle (`genset_device`).
    pub struct Genset {
        /// Asked to work.
        pub enabled: bool,
        /// Asked to stop.
        pub disabled: bool,
        /// Runs.
        pub active: bool,
        /// The time of the start \[s\].
        pub timer: f64,
        /// The starter turns it.
        pub cranking: bool,
        /// The revolutions it heads for \[1/s\].
        pub target: f64,
        /// The fuel in its tank \[l\]; starts full.
        pub fuel_level: f64,
        /// What holds it stopped, until its start request is taken back.
        pub fault: GensetFault,
        /// Its revolutions \[1/s\].
        pub revolutions: f64,
        /// Its voltage \[V\].
        pub voltage: f64,
        /// The power it gives \[kW\]: to the traction, and with `GensetHeating` to the heating.
        pub output: f64,
        /// What the heating and the cars of the high voltage line take of it \[kW\], with `GensetHeating` (`auxiliary_load`).
        pub auxiliary_load: f64,
        /// The fuel it burns \[l/h\].
        pub fuel_flow: f64,
        /// The fuel it burnt so far \[l\].
        pub fuel_used: f64,
    }

    /// One power circuit of the vehicle (`PowerCircuits`).
    pub struct PowerCircuit {
        /// The voltage from the sources of the vehicle \[V\].
        pub voltage: f64,
        /// The current drawn \[A\].
        pub current: f64,
    }

    /// The power circuits which pass to the coupled vehicles (`PowerCircuits`).
    pub struct PowerCircuits {
        /// 24 V.
        pub v24: PowerCircuit,
        /// 110 V.
        pub v110: PowerCircuit,
        /// 3 x 400 V.
        pub v3x400: PowerCircuit,
        /// The high voltage of the train line.
        pub high: PowerCircuit,
    }

    /// The lights of the vehicle.
    pub struct Lights {
        /// The position of the switch of the lights (`LightsPos`).
        pub position: i32,
        /// The position of the dimmer (`DimmerPosition`).
        pub dimmer: i32,
        /// What is lit at each end, for the current (`LitLights`).
        pub lit: ByEnd<LampSet>,
        /// The compartment lights: switched on, off (`CompartmentLights`).
        pub compartments: crate::types::Device,
        /// How bright the compartment lights are to be, 0 to 1 (`CompartmentLights.dimming`).
        pub compartment_dimming: f32 = 1.0,
        /// How bright they are, 0 to 1 (`CompartmentLights.intensity`).
        pub compartment_intensity: f32,
    }

    /// The energy taken from the line and given back \[kWh\] (`EnergyMeter`).
    pub struct EnergyMeter {
        /// Taken.
        pub drawn: f64,
        /// Given back.
        pub returned: f64,
    }

    /// The electric equipment beside the traction.
    pub struct ElectricState {
        /// The battery and what it feeds.
        pub low_voltage: LowVoltage,
        /// The converter.
        pub converter: PowerConverter,
        /// The pantographs by the end they stand at.
        pub pantographs: ByEnd<Pantograph>,
        /// Their voltage and switches.
        pub pantograph_circuit: PantographCircuit,
        /// Their air.
        pub pantograph_air: PantographAir,
        /// The generator set.
        pub genset: Genset,
        /// Where the traction takes its power from.
        pub traction_mode: TractionMode,
        /// The power circuits.
        pub circuits: PowerCircuits,
        /// The heating of the train.
        pub heating: Heating,
        /// The lights.
        pub lights: Lights,
        /// The energy meter.
        pub energy: EnergyMeter,
    }
}
