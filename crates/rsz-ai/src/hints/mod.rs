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
    ($($(#[$doc:meta])* $name:ident $key:literal $original:literal,)*) => {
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

            /// The one with that name in the original (`driver_hint`), as the lessons of sceneries have it.
            pub fn from_original(name: &str) -> Option<Self> {
                if name.is_empty() {
                    // those the original has none of
                    return None;
                }
                match name {
                    $($original => Some(Self::$name),)*
                    _ => None,
                }
            }
        }
    };
}

hints! {
    /// Switch on battery (`batteryon`).
    BatteryOn "battery_on" "batteryon",
    /// Switch off battery (`batteryoff`).
    BatteryOff "battery_off" "batteryoff",
    /// Switch on radio (`radioon`).
    RadioOn "radio_on" "radioon",
    /// Switch off radio (`radiooff`).
    RadioOff "radio_off" "radiooff",
    /// Close radio fuse (`radiofuseon`).
    RadioFuseOn "radio_fuse_on" "radiofuseon",
    /// Tune into channel `{0}` (`radiochannel`).
    RadioChannel "radio_channel" "radiochannel",
    /// Switch on oil pump (`oilpumpon`).
    OilPumpOn "oil_pump_on" "oilpumpon",
    /// Switch off oil pump (`oilpumpoff`).
    OilPumpOff "oil_pump_off" "oilpumpoff",
    /// Switch on fuel pump (`fuelpumpon`).
    FuelPumpOn "fuel_pump_on" "fuelpumpon",
    /// Switch off fuel pump (`fuelpumpoff`).
    FuelPumpOff "fuel_pump_off" "fuelpumpoff",
    /// Switch pantograph 3-way valve to primary air source (`pantographairsourcesetmain`).
    PantographAirFromMain "pantograph_air_from_main" "pantographairsourcesetmain",
    /// Switch pantograph 3-way valve to auxiliary air source (`pantographairsourcesetauxiliary`).
    PantographAirFromCompressor "pantograph_air_from_compressor" "pantographairsourcesetauxiliary",
    /// Switch on pantograph compressor (`pantographcompressoron`).
    PantographCompressorOn "pantograph_compressor_on" "pantographcompressoron",
    /// Switch off pantograph compressor (`pantographcompressoroff`).
    PantographCompressorOff "pantograph_compressor_off" "pantographcompressoroff",
    /// Enable pantographs valve (`pantographsvalveon`).
    PantographsValveOn "pantographs_valve_on" "pantographsvalveon",
    /// Disable pantographs valve (`pantographsvalveoff`).
    PantographsValveOff "pantographs_valve_off" "pantographsvalveoff",
    /// Raise pantograph A (`frontpantographvalveon`).
    FrontPantographUp "front_pantograph_up" "frontpantographvalveon",
    /// Lower pantograph A (`frontpantographvalveoff`).
    FrontPantographDown "front_pantograph_down" "frontpantographvalveoff",
    /// Raise pantograph B (`rearpantographvalveon`).
    RearPantographUp "rear_pantograph_up" "rearpantographvalveon",
    /// Lower pantograph B (`rearpantographvalveoff`).
    RearPantographDown "rear_pantograph_down" "rearpantographvalveoff",
    /// Switch on converter (`converteron`).
    ConverterOn "converter_on" "converteron",
    /// Switch off converter (`converteroff`).
    ConverterOff "converter_off" "converteroff",
    /// Reset converter overload relay (`primaryconverteroverloadreset`).
    ConverterRelayReset "converter_relay_reset" "primaryconverteroverloadreset",
    /// Reset main circuit ground relay (`maincircuitgroundreset`).
    GroundRelayReset "ground_relay_reset" "maincircuitgroundreset",
    /// Reset traction motors overload relay (`tractionnmotoroverloadreset`).
    MotorRelayReset "motor_relay_reset" "tractionnmotoroverloadreset",
    /// Close line breaker (`linebreakerclose`).
    LineBreakerClose "line_breaker_close" "linebreakerclose",
    /// Open line breaker (`linebreakeropen`).
    LineBreakerOpen "line_breaker_open" "linebreakeropen",
    /// Switch on compressor (`compressoron`).
    CompressorOn "compressor_on" "compressoron",
    /// Switch off compressor (`compressoroff`).
    CompressorOff "compressor_off" "compressoroff",
    /// Switch on front motor blowers (`frontmotorblowerson`).
    FrontBlowersOn "front_blowers_on" "frontmotorblowerson",
    /// Switch off front motor blowers (`frontmotorblowersoff`).
    FrontBlowersOff "front_blowers_off" "frontmotorblowersoff",
    /// Switch on rear motor blowers (`rearmotorblowerson`).
    RearBlowersOn "rear_blowers_on" "rearmotorblowerson",
    /// Switch off rear motor blowers (`rearmotorblowersoff`).
    RearBlowersOff "rear_blowers_off" "rearmotorblowersoff",
    /// Apply spring brake (`springbrakeon`).
    SpringBrakeOn "spring_brake_on" "springbrakeon",
    /// Release spring brake (`springbrakeoff`).
    SpringBrakeOff "spring_brake_off" "springbrakeoff",
    /// Apply manual brake (`manualbrakon`).
    HandBrakeOn "hand_brake_on" "manualbrakon",
    /// Release manual brake (`manualbrakoff`).
    HandBrakeOff "hand_brake_off" "manualbrakoff",
    /// Set engine to idle (`mastercontrollersetidle`).
    ControllerToIdle "controller_to_idle" "mastercontrollersetidle",
    /// Set master controller to series mode (`mastercontrollersetseriesmode`).
    ControllerToSeries "controller_to_series" "mastercontrollersetseriesmode",
    /// Switch on water heater (`waterheateron`).
    WaterHeaterOn "water_heater_on" "waterheateron",
    /// Switch off water heater (`waterheateroff`).
    WaterHeaterOff "water_heater_off" "waterheateroff",
    /// Switch on water heater breaker (`waterheaterbreakeron`).
    WaterHeaterBreakerOn "water_heater_breaker_on" "waterheaterbreakeron",
    /// Switch off water heater breaker (`waterheaterbreakeroff`).
    WaterHeaterBreakerOff "water_heater_breaker_off" "waterheaterbreakeroff",
    /// Switch on water pump (`waterpumpon`).
    WaterPumpOn "water_pump_on" "waterpumpon",
    /// Switch off water pump (`waterpumpoff`).
    WaterPumpOff "water_pump_off" "waterpumpoff",
    /// Switch on water pump breaker (`waterpumpbreakeron`).
    WaterPumpBreakerOn "water_pump_breaker_on" "waterpumpbreakeron",
    /// Switch off water pump breaker (`waterpumpbreakeroff`).
    WaterPumpBreakerOff "water_pump_breaker_off" "waterpumpbreakeroff",
    /// Link water circuits (`watercircuitslinkon`).
    WaterCircuitsLinkOn "water_circuits_link_on" "watercircuitslinkon",
    /// Unlink water circuits (`watercircuitslinkoff`).
    WaterCircuitsLinkOff "water_circuits_link_off" "watercircuitslinkoff",
    /// Wait for warm up to complete (`waittemperaturetoolow`).
    WaitTemperature "wait_temperature" "waittemperaturetoolow",
    /// Set master controller to neutral (`mastercontrollersetzerospeed`).
    ControllerToZero "controller_to_zero" "mastercontrollersetzerospeed",
    /// Set master controller to position `{0}` (`mastercontrollersetreverserunlock`).
    ControllerUnlockReverser "controller_unlock_reverser" "mastercontrollersetreverserunlock",
    /// Set brake controller to pipe filling mode (`trainbrakesetpipeunlock`).
    TrainBrakeUnlockPipe "train_brake_unlock_pipe" "trainbrakesetpipeunlock",
    /// Release train brake (`trainbrakerelease`).
    TrainBrakeRelease "train_brake_release" "trainbrakerelease",
    /// Apply train brake (`trainbrakeapply`).
    TrainBrakeApply "train_brake_apply" "trainbrakeapply",
    /// Set reverser to forward (`directionforward`).
    DirectionForward "direction_forward" "directionforward",
    /// Set reverser to reverse (`directionbackward`).
    DirectionBackward "direction_backward" "directionbackward",
    /// Switch reverser to opposite direction (`directionother`).
    DirectionOther "direction_other" "directionother",
    /// Set reverser to neutral (`directionnone`).
    DirectionNone "direction_none" "directionnone",
    /// Wait for main reservoir to fill (`waitpressuretoolow`).
    WaitPressure "wait_pressure" "waitpressuretoolow",
    /// Wait for sufficient air pressure in pantograph subsystem (`waitpantographpressuretoolow`).
    WaitPantographPressure "wait_pantograph_pressure" "waitpantographpressuretoolow",
    /// Wait for the train brakes to charge (`waitbrakecharge`).
    WaitBrakeCharge "wait_brake_charge" "waitbrakecharge",
    /// Switch on sanding (`sandingon`).
    SandOn "sand_on" "sandingon",
    /// Switch off sanding (`sandingoff`).
    SandOff "sand_off" "sandingoff",
    /// Switch on door locks (`consistdoorlockson`).
    DoorLocksOn "door_locks_on" "consistdoorlockson",
    /// Switch on departure signal (`departuresignalon`).
    DepartureSignalOn "departure_signal_on" "departuresignalon",
    /// Switch off departure signal (`departuresignaloff`).
    DepartureSignalOff "departure_signal_off" "departuresignaloff",
    /// Open doors (`doorrightopen`).
    RightDoorsOpen "right_doors_open" "doorrightopen",
    /// Close doors (`doorrightclose`).
    RightDoorsClose "right_doors_close" "doorrightclose",
    /// Open doors (`doorleftopen`).
    LeftDoorsOpen "left_doors_open" "doorleftopen",
    /// Close doors (`doorleftclose`).
    LeftDoorsClose "left_doors_close" "doorleftclose",
    /// Grant permit to open doors (`doorrightpermiton`).
    RightDoorsPermit "right_doors_permit" "doorrightpermiton",
    /// Revoke permit to open doors (`doorrightpermitoff`).
    RightDoorsForbid "right_doors_forbid" "doorrightpermitoff",
    /// Grant permit to open doors (`doorleftpermiton`).
    LeftDoorsPermit "left_doors_permit" "doorleftpermiton",
    /// Revoke permit to open doors (`doorleftpermitoff`).
    LeftDoorsForbid "left_doors_forbid" "doorleftpermitoff",
    /// Switch on doorsteps (`doorstepon`).
    DoorStepsOn "door_steps_on" "doorstepon",
    /// Switch off doorsteps (`doorstepoff`).
    DoorStepsOff "door_steps_off" "doorstepoff",
    /// Sound the horn (`hornon`).
    HornOn "horn_on" "hornon",
    /// Switch off horn (`hornoff`).
    HornOff "horn_off" "hornoff",
    /// Switch on consist lights (`consistlightson`).
    TrainLightsOn "train_lights_on" "consistlightson",
    /// Switch off consist lights (`consistlightsoff`).
    TrainLightsOff "train_lights_off" "consistlightsoff",
    /// Switch on consist heating (`consistheatingon`).
    TrainHeatingOn "train_heating_on" "consistheatingon",
    /// Switch off consist heating (`consistheatingoff`).
    TrainHeatingOff "train_heating_off" "consistheatingoff",
    /// Acknowledge alerter (`securitysystemreset`).
    AcknowledgeAlerter "acknowledge_alerter" "securitysystemreset",
    /// Acknowledge SHP (`shpsystemreset`).
    AcknowledgeCabSignal "acknowledge_cab_signal" "shpsystemreset",
    /// Attach coupling adapter (`couplingadapterattach`).
    AdapterAttach "adapter_attach" "couplingadapterattach",
    /// Remove coupling adapter (`couplingadapterremove`).
    AdapterRemove "adapter_remove" "couplingadapterremove",
    /// Switch off field shunting (`secondcontrollersetzero`).
    SecondControllerToZero "second_controller_to_zero" "secondcontrollersetzero",
    /// Reduce tractive force (`tractiveforcedecrease`).
    PowerLess "power_less" "tractiveforcedecrease",
    /// Increase tractive force (`tractiveforceincrease`).
    PowerMore "power_more" "tractiveforceincrease",
    /// Reduce braking force (`brakingforcedecrease`).
    BrakeLess "brake_less" "brakingforcedecrease",
    /// Increase braking force (`brakingforceincrease`).
    BrakeMore "brake_more" "brakingforceincrease",
    /// Release train brakes (`brakingforcesetzero`).
    BrakesRelease "brakes_release" "brakingforcesetzero",
    /// Lap train brake (`brakingforcelap`).
    BrakeLap "brake_lap" "brakingforcelap",
    /// Apply independent brake (`independentbrakeapply`).
    IndependentBrakeApply "independent_brake_apply" "independentbrakeapply",
    /// Release independent brake (`independentbrakerelease`).
    IndependentBrakeRelease "independent_brake_release" "independentbrakerelease",
    /// Apply anti slip brake (`antislip`).
    AntiSlip "anti_slip" "antislip",
    /// Wait for passenger exchange to complete (`waitloadexchange`).
    WaitLoadExchange "wait_load_exchange" "waitloadexchange",
    /// Wait for departure time (`waitdeparturetime`).
    WaitDepartureTime "wait_departure_time" "waitdeparturetime",
    /// Switch on Pc 1 head lamp code (`headcodepc1`).
    HeadLampsPc1 "head_lamps_pc1" "headcodepc1",
    /// Switch on Pc 2 head lamp code (`headcodepc2`).
    HeadLampsPc2 "head_lamps_pc2" "headcodepc2",
    /// Switch on Pc 5 tail lamp code (`headcodepc5`).
    TailLampsPc5 "tail_lamps_pc5" "headcodepc5",
    /// Switch on Tb 1 head lamp code (`headcodetb1`).
    ShuntLampsTb1 "shunt_lamps_tb1" "headcodetb1",
    /// Switch off lights (`lightsoff`).
    LampsOff "lamps_off" "lightsoff",
    /// Actuate (`releaseron`).
    ReleaserOn "releaser_on" "releaseron",
    /// Stop actuating (`releaseroff`).
    ReleaserOff "releaser_off" "releaseroff",
    /// Apply tractive force to compress buffers (`bufferscompress`).
    BuffersCompress "buffers_compress" "bufferscompress",
    /// Activate cabin (`cabactivation`).
    CabActivate "cab_activate" "cabactivation",
    /// Deactivate cabin (`cabdeactivation`).
    CabDeactivate "cab_deactivate" "cabdeactivation",
    /// Wait for the signal of the person who is the conductor, at the stop `{0}` of the timetable. The original has none.
    WaitConductor "wait_conductor" "",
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
