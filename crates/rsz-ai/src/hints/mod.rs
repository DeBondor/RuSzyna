// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driverhints_def.h, application/driverhints.cpp (hint, update_hints, remove_hint)
//! The steps of a driver: each is a hint for a person until it is done, and the computer does it at once.
//!
//! What each of them does is in [`cues`], when it is done in [`done`]. The texts for the player are asked for by [`Hint::text_key`].

pub mod cues;
pub mod done;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

macro_rules! hints {
    ($($(#[$doc:meta])* $name:ident $key:literal,)*) => {
        /// A step (`driver_hint`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum Hint {
            $($(#[$doc])* $name,)*
        }

        impl Hint {
            /// All of them, in the order of the original.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            /// The key of its text. Those with a number take it as `{0}`.
            pub fn text_key(self) -> &'static str {
                match self {
                    $(Self::$name => concat!("ai.hint.", $key),)*
                }
            }
        }
    };
}

hints! {
    /// Switch on battery (`batteryon`).
    BatteryOn "battery_on",
    /// Switch off battery (`batteryoff`).
    BatteryOff "battery_off",
    /// Switch on radio (`radioon`).
    RadioOn "radio_on",
    /// Switch off radio (`radiooff`).
    RadioOff "radio_off",
    /// Close radio fuse (`radiofuseon`).
    RadioFuseOn "radio_fuse_on",
    /// Tune into channel `{0}` (`radiochannel`).
    RadioChannel "radio_channel",
    /// Switch on oil pump (`oilpumpon`).
    OilPumpOn "oil_pump_on",
    /// Switch off oil pump (`oilpumpoff`).
    OilPumpOff "oil_pump_off",
    /// Switch on fuel pump (`fuelpumpon`).
    FuelPumpOn "fuel_pump_on",
    /// Switch off fuel pump (`fuelpumpoff`).
    FuelPumpOff "fuel_pump_off",
    /// Switch pantograph 3-way valve to primary air source (`pantographairsourcesetmain`).
    PantographAirFromMain "pantograph_air_from_main",
    /// Switch pantograph 3-way valve to auxiliary air source (`pantographairsourcesetauxiliary`).
    PantographAirFromCompressor "pantograph_air_from_compressor",
    /// Switch on pantograph compressor (`pantographcompressoron`).
    PantographCompressorOn "pantograph_compressor_on",
    /// Switch off pantograph compressor (`pantographcompressoroff`).
    PantographCompressorOff "pantograph_compressor_off",
    /// Enable pantographs valve (`pantographsvalveon`).
    PantographsValveOn "pantographs_valve_on",
    /// Disable pantographs valve (`pantographsvalveoff`).
    PantographsValveOff "pantographs_valve_off",
    /// Raise pantograph A (`frontpantographvalveon`).
    FrontPantographUp "front_pantograph_up",
    /// Lower pantograph A (`frontpantographvalveoff`).
    FrontPantographDown "front_pantograph_down",
    /// Raise pantograph B (`rearpantographvalveon`).
    RearPantographUp "rear_pantograph_up",
    /// Lower pantograph B (`rearpantographvalveoff`).
    RearPantographDown "rear_pantograph_down",
    /// Switch on converter (`converteron`).
    ConverterOn "converter_on",
    /// Switch off converter (`converteroff`).
    ConverterOff "converter_off",
    /// Reset converter overload relay (`primaryconverteroverloadreset`).
    ConverterRelayReset "converter_relay_reset",
    /// Reset main circuit ground relay (`maincircuitgroundreset`).
    GroundRelayReset "ground_relay_reset",
    /// Reset traction motors overload relay (`tractionnmotoroverloadreset`).
    MotorRelayReset "motor_relay_reset",
    /// Close line breaker (`linebreakerclose`).
    LineBreakerClose "line_breaker_close",
    /// Open line breaker (`linebreakeropen`).
    LineBreakerOpen "line_breaker_open",
    /// Switch on compressor (`compressoron`).
    CompressorOn "compressor_on",
    /// Switch off compressor (`compressoroff`).
    CompressorOff "compressor_off",
    /// Switch on front motor blowers (`frontmotorblowerson`).
    FrontBlowersOn "front_blowers_on",
    /// Switch off front motor blowers (`frontmotorblowersoff`).
    FrontBlowersOff "front_blowers_off",
    /// Switch on rear motor blowers (`rearmotorblowerson`).
    RearBlowersOn "rear_blowers_on",
    /// Switch off rear motor blowers (`rearmotorblowersoff`).
    RearBlowersOff "rear_blowers_off",
    /// Apply spring brake (`springbrakeon`).
    SpringBrakeOn "spring_brake_on",
    /// Release spring brake (`springbrakeoff`).
    SpringBrakeOff "spring_brake_off",
    /// Apply manual brake (`manualbrakon`).
    HandBrakeOn "hand_brake_on",
    /// Release manual brake (`manualbrakoff`).
    HandBrakeOff "hand_brake_off",
    /// Set engine to idle (`mastercontrollersetidle`).
    ControllerToIdle "controller_to_idle",
    /// Set master controller to series mode (`mastercontrollersetseriesmode`).
    ControllerToSeries "controller_to_series",
    /// Switch on water heater (`waterheateron`).
    WaterHeaterOn "water_heater_on",
    /// Switch off water heater (`waterheateroff`).
    WaterHeaterOff "water_heater_off",
    /// Switch on water heater breaker (`waterheaterbreakeron`).
    WaterHeaterBreakerOn "water_heater_breaker_on",
    /// Switch off water heater breaker (`waterheaterbreakeroff`).
    WaterHeaterBreakerOff "water_heater_breaker_off",
    /// Switch on water pump (`waterpumpon`).
    WaterPumpOn "water_pump_on",
    /// Switch off water pump (`waterpumpoff`).
    WaterPumpOff "water_pump_off",
    /// Switch on water pump breaker (`waterpumpbreakeron`).
    WaterPumpBreakerOn "water_pump_breaker_on",
    /// Switch off water pump breaker (`waterpumpbreakeroff`).
    WaterPumpBreakerOff "water_pump_breaker_off",
    /// Link water circuits (`watercircuitslinkon`).
    WaterCircuitsLinkOn "water_circuits_link_on",
    /// Unlink water circuits (`watercircuitslinkoff`).
    WaterCircuitsLinkOff "water_circuits_link_off",
    /// Wait for warm up to complete (`waittemperaturetoolow`).
    WaitTemperature "wait_temperature",
    /// Set master controller to neutral (`mastercontrollersetzerospeed`).
    ControllerToZero "controller_to_zero",
    /// Set master controller to position `{0}` (`mastercontrollersetreverserunlock`).
    ControllerUnlockReverser "controller_unlock_reverser",
    /// Set brake controller to pipe filling mode (`trainbrakesetpipeunlock`).
    TrainBrakeUnlockPipe "train_brake_unlock_pipe",
    /// Release train brake (`trainbrakerelease`).
    TrainBrakeRelease "train_brake_release",
    /// Apply train brake (`trainbrakeapply`).
    TrainBrakeApply "train_brake_apply",
    /// Set reverser to forward (`directionforward`).
    DirectionForward "direction_forward",
    /// Set reverser to reverse (`directionbackward`).
    DirectionBackward "direction_backward",
    /// Switch reverser to opposite direction (`directionother`).
    DirectionOther "direction_other",
    /// Set reverser to neutral (`directionnone`).
    DirectionNone "direction_none",
    /// Wait for main reservoir to fill (`waitpressuretoolow`).
    WaitPressure "wait_pressure",
    /// Wait for sufficient air pressure in pantograph subsystem (`waitpantographpressuretoolow`).
    WaitPantographPressure "wait_pantograph_pressure",
    /// Wait for the train brakes to charge (`waitbrakecharge`).
    WaitBrakeCharge "wait_brake_charge",
    /// Switch on sanding (`sandingon`).
    SandOn "sand_on",
    /// Switch off sanding (`sandingoff`).
    SandOff "sand_off",
    /// Switch on door locks (`consistdoorlockson`).
    DoorLocksOn "door_locks_on",
    /// Switch on departure signal (`departuresignalon`).
    DepartureSignalOn "departure_signal_on",
    /// Switch off departure signal (`departuresignaloff`).
    DepartureSignalOff "departure_signal_off",
    /// Open doors (`doorrightopen`).
    RightDoorsOpen "right_doors_open",
    /// Close doors (`doorrightclose`).
    RightDoorsClose "right_doors_close",
    /// Open doors (`doorleftopen`).
    LeftDoorsOpen "left_doors_open",
    /// Close doors (`doorleftclose`).
    LeftDoorsClose "left_doors_close",
    /// Grant permit to open doors (`doorrightpermiton`).
    RightDoorsPermit "right_doors_permit",
    /// Revoke permit to open doors (`doorrightpermitoff`).
    RightDoorsForbid "right_doors_forbid",
    /// Grant permit to open doors (`doorleftpermiton`).
    LeftDoorsPermit "left_doors_permit",
    /// Revoke permit to open doors (`doorleftpermitoff`).
    LeftDoorsForbid "left_doors_forbid",
    /// Switch on doorsteps (`doorstepon`).
    DoorStepsOn "door_steps_on",
    /// Switch off doorsteps (`doorstepoff`).
    DoorStepsOff "door_steps_off",
    /// Sound the horn (`hornon`).
    HornOn "horn_on",
    /// Switch off horn (`hornoff`).
    HornOff "horn_off",
    /// Switch on consist lights (`consistlightson`).
    TrainLightsOn "train_lights_on",
    /// Switch off consist lights (`consistlightsoff`).
    TrainLightsOff "train_lights_off",
    /// Switch on consist heating (`consistheatingon`).
    TrainHeatingOn "train_heating_on",
    /// Switch off consist heating (`consistheatingoff`).
    TrainHeatingOff "train_heating_off",
    /// Acknowledge alerter (`securitysystemreset`).
    AcknowledgeAlerter "acknowledge_alerter",
    /// Acknowledge SHP (`shpsystemreset`).
    AcknowledgeCabSignal "acknowledge_cab_signal",
    /// Attach coupling adapter (`couplingadapterattach`).
    AdapterAttach "adapter_attach",
    /// Remove coupling adapter (`couplingadapterremove`).
    AdapterRemove "adapter_remove",
    /// Switch off field shunting (`secondcontrollersetzero`).
    SecondControllerToZero "second_controller_to_zero",
    /// Reduce tractive force (`tractiveforcedecrease`).
    PowerLess "power_less",
    /// Increase tractive force (`tractiveforceincrease`).
    PowerMore "power_more",
    /// Reduce braking force (`brakingforcedecrease`).
    BrakeLess "brake_less",
    /// Increase braking force (`brakingforceincrease`).
    BrakeMore "brake_more",
    /// Release train brakes (`brakingforcesetzero`).
    BrakesRelease "brakes_release",
    /// Lap train brake (`brakingforcelap`).
    BrakeLap "brake_lap",
    /// Apply independent brake (`independentbrakeapply`).
    IndependentBrakeApply "independent_brake_apply",
    /// Release independent brake (`independentbrakerelease`).
    IndependentBrakeRelease "independent_brake_release",
    /// Apply anti slip brake (`antislip`).
    AntiSlip "anti_slip",
    /// Wait for passenger exchange to complete (`waitloadexchange`).
    WaitLoadExchange "wait_load_exchange",
    /// Wait for departure time (`waitdeparturetime`).
    WaitDepartureTime "wait_departure_time",
    /// Switch on Pc 1 head lamp code (`headcodepc1`).
    HeadLampsPc1 "head_lamps_pc1",
    /// Switch on Pc 2 head lamp code (`headcodepc2`).
    HeadLampsPc2 "head_lamps_pc2",
    /// Switch on Pc 5 tail lamp code (`headcodepc5`).
    TailLampsPc5 "tail_lamps_pc5",
    /// Switch on Tb 1 head lamp code (`headcodetb1`).
    ShuntLampsTb1 "shunt_lamps_tb1",
    /// Switch off lights (`lightsoff`).
    LampsOff "lamps_off",
    /// Actuate (`releaseron`).
    ReleaserOn "releaser_on",
    /// Stop actuating (`releaseroff`).
    ReleaserOff "releaser_off",
    /// Apply tractive force to compress buffers (`bufferscompress`).
    BuffersCompress "buffers_compress",
    /// Activate cabin (`cabactivation`).
    CabActivate "cab_activate",
    /// Deactivate cabin (`cabdeactivation`).
    CabDeactivate "cab_deactivate",
    /// Wait for the signal of the person who is the conductor, at the stop `{0}` of the timetable. The original has none.
    WaitConductor "wait_conductor",
}

/// A step waiting to be done, with its number: a channel, a position, a force...
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    /// What.
    pub hint: Hint,
    /// Its number, 0 where it has none.
    pub parameter: f32,
}

/// The steps waiting to be done, the oldest first (`m_hints`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hints(Vec<Waiting>);

impl Hints {
    /// Those which wait.
    pub fn iter(&self) -> impl Iterator<Item = &Waiting> {
        self.0.iter()
    }

    /// Whether one waits.
    pub fn has(&self, hint: Hint) -> bool {
        self.0.iter().any(|waiting| waiting.hint == hint)
    }

    /// Puts one down, or changes the number of the one there.
    pub(crate) fn add(&mut self, hint: Hint, parameter: f32) {
        match self.0.iter_mut().find(|waiting| waiting.hint == hint) {
            Some(waiting) => waiting.parameter = parameter,
            None => self.0.push(Waiting { hint, parameter }),
        }
    }

    /// Takes one back.
    pub(crate) fn remove(&mut self, hint: Hint) {
        self.0.retain(|waiting| waiting.hint != hint);
    }

    /// Takes those out which are done.
    pub(crate) fn keep(&mut self, mut waits: impl FnMut(&Waiting) -> bool) {
        self.0.retain(|waiting| waits(waiting));
    }
}
