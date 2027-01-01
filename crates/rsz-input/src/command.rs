// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/command.h, input/command.cpp, input/commanddescriptions.cpp
//! The commands of the simulator, in the order and under the names MaSzyna gives them.

use crate::text::{Language, Text};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

/// Who carries a command out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// The vehicle the player drives, or the one nearest to them.
    Vehicle,
    /// The player's own camera or body. Never leaves the player's computer.
    Entity,
    /// The whole session. In multiplayer the host decides.
    Simulation,
}

/// How often a command works between its press and its release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Once for every event sent.
    OneOff,
    /// In every step of the simulation until the release; see [`crate::ContinuousCommands`].
    Continuous,
}

/// What the receiver of a command does with its press, repeats and release. Taken from the handlers of
/// `vehicle/cab/*commands.cpp`; it says how a key, a button or an axis has to treat the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Response {
    /// Acts once, on the press.
    Press,
    /// Acts on the press and again on every repeat, one position at a time.
    Repeat,
    /// The release matters too: a push button, a horn, sanding.
    Hold,
    /// Takes a number: the position of a handle, a movement. For axes, sliders and desks, not for keys.
    Value,
    /// An order with contents of its own (a name, a time), given by menus and scripts. It can't be bound.
    Order,
}

/// What a command has to do with, for showing them in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// The player's body.
    Walking,
    /// Master, second and dynamic brake controllers, the reverser.
    Controllers,
    /// Brakes and sanding.
    Brakes,
    /// Alerter, cab signalling and horns.
    Safety,
    /// Line breaker, converter, compressor, battery.
    Power,
    /// Pantographs and their air.
    Pantographs,
    /// Engine, fuel, oil and cooling.
    Engine,
    /// Cruise control.
    SpeedControl,
    /// Doors, steps and mirrors.
    Doors,
    /// Lights inside and outside.
    Lights,
    /// The radio.
    Radio,
    /// Coupling vehicles.
    Couplers,
    /// Whatever else a cab has.
    Extras,
    /// The camera.
    View,
    /// The game itself.
    Game,
    /// For testing.
    Debug,
    /// Orders from menus and scripts.
    Orders,
}

impl Group {
    /// The heading of the group.
    pub fn text(self, language: Language) -> &'static str {
        let (english, polish) = match self {
            Group::Walking => ("On foot", "Pieszo"),
            Group::Controllers => ("Controllers", "Nastawniki"),
            Group::Brakes => ("Brakes and sand", "Hamulce i piasek"),
            Group::Safety => ("Safety and horns", "Bezpieczeństwo i syreny"),
            Group::Power => ("Electrical equipment", "Urządzenia elektryczne"),
            Group::Pantographs => ("Pantographs", "Pantografy"),
            Group::Engine => ("Engine and cooling", "Silnik i chłodzenie"),
            Group::SpeedControl => ("Cruise control", "Tempomat"),
            Group::Doors => ("Doors", "Drzwi"),
            Group::Lights => ("Lights", "Światła"),
            Group::Radio => ("Radio", "Radio"),
            Group::Couplers => ("Couplers", "Sprzęgi"),
            Group::Extras => ("Other cab equipment", "Pozostałe wyposażenie kabiny"),
            Group::View => ("View", "Widok"),
            Group::Game => ("Game", "Gra"),
            Group::Debug => ("Testing", "Testowanie"),
            Group::Orders => ("Orders", "Polecenia"),
        };
        match language {
            Language::English => english,
            Language::Polish => polish,
        }
    }
}

/// The fixed properties of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    /// The stable name.
    pub name: &'static str,
    /// Who carries it out.
    pub target: Target,
    /// How often it works while held.
    pub mode: Mode,
    /// What it does with a press, a repeat and a release.
    pub response: Response,
    /// What it has to do with.
    pub group: Group,
}

macro_rules! commands {
    ($($variant:ident $name:literal $target:ident $mode:ident $response:ident $group:ident;)*) => {
        /// A command, for the vehicle, the player or the session. The number of a command is its place in `user_command` of
        /// the C++, so new ones are only ever added at the end.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u16)]
        pub enum Command {
            $(#[doc = concat!("`", $name, "`")] $variant,)*
        }

        impl Command {
            /// Every command, by number.
            pub const ALL: &[Command] = &[$(Command::$variant,)*];
        }

        static INFO: &[CommandInfo] = &[$(CommandInfo {
            name: $name,
            target: Target::$target,
            mode: Mode::$mode,
            response: Response::$response,
            group: Group::$group,
        },)*];
    };
}

commands! {
    AiDriverEnable "aidriverenable" Vehicle OneOff Press Game;
    AiDriverDisable "aidriverdisable" Vehicle OneOff Press Game;
    JointControllerSet "jointcontrollerset" Vehicle OneOff Value Controllers;
    MasterControllerIncrease "mastercontrollerincrease" Vehicle OneOff Repeat Controllers;
    MasterControllerIncreaseFast "mastercontrollerincreasefast" Vehicle OneOff Repeat Controllers;
    MasterControllerDecrease "mastercontrollerdecrease" Vehicle OneOff Repeat Controllers;
    MasterControllerDecreaseFast "mastercontrollerdecreasefast" Vehicle OneOff Repeat Controllers;
    MasterControllerSet "mastercontrollerset" Vehicle OneOff Value Controllers;
    DynamicBrakeControllerIncrease "dynamicbrakecontrollerincrease" Vehicle OneOff Repeat Controllers;
    DynamicBrakeControllerDecrease "dynamicbrakecontrollerdecrease" Vehicle OneOff Repeat Controllers;
    DynamicBrakeControllerSet "dynamicbrakecontrollerset" Vehicle OneOff Value Controllers;
    DynamicBrakeControllerIncreaseFast "dynamicbrakecontrollerincreasefast" Vehicle OneOff Press Controllers;
    DynamicBrakeControllerDecreaseFast "dynamicbrakecontrollerdecreasefast" Vehicle OneOff Press Controllers;
    SecondControllerIncrease "secondcontrollerincrease" Vehicle OneOff Repeat Controllers;
    SecondControllerIncreaseFast "secondcontrollerincreasefast" Vehicle OneOff Repeat Controllers;
    SecondControllerDecrease "secondcontrollerdecrease" Vehicle OneOff Repeat Controllers;
    SecondControllerDecreaseFast "secondcontrollerdecreasefast" Vehicle OneOff Repeat Controllers;
    SecondControllerSet "secondcontrollerset" Vehicle OneOff Value Controllers;
    MuCurrentIndicatorOtherSourceActivate "mucurrentindicatorothersourceactivate" Vehicle OneOff Hold Extras;
    IndependentBrakeIncrease "independentbrakeincrease" Vehicle Continuous Repeat Brakes;
    IndependentBrakeIncreaseFast "independentbrakeincreasefast" Vehicle OneOff Hold Brakes;
    IndependentBrakeDecrease "independentbrakedecrease" Vehicle Continuous Repeat Brakes;
    IndependentBrakeDecreaseFast "independentbrakedecreasefast" Vehicle OneOff Hold Brakes;
    IndependentBrakeSet "independentbrakeset" Vehicle OneOff Value Brakes;
    IndependentBrakeBailOff "independentbrakebailoff" Vehicle OneOff Hold Brakes;
    UniversalBrakeButton1 "universalbrakebutton1" Vehicle OneOff Hold Brakes;
    UniversalBrakeButton2 "universalbrakebutton2" Vehicle OneOff Hold Brakes;
    UniversalBrakeButton3 "universalbrakebutton3" Vehicle OneOff Hold Brakes;
    TrainBrakeIncrease "trainbrakeincrease" Vehicle Continuous Repeat Brakes;
    TrainBrakeDecrease "trainbrakedecrease" Vehicle Continuous Repeat Brakes;
    TrainBrakeSet "trainbrakeset" Vehicle OneOff Value Brakes;
    TrainBrakeCharging "trainbrakecharging" Vehicle OneOff Repeat Brakes;
    TrainBrakeRelease "trainbrakerelease" Vehicle OneOff Press Brakes;
    TrainBrakeFirstService "trainbrakefirstservice" Vehicle OneOff Press Brakes;
    TrainBrakeService "trainbrakeservice" Vehicle OneOff Press Brakes;
    TrainBrakeFullService "trainbrakefullservice" Vehicle OneOff Press Brakes;
    TrainBrakeHandleOff "trainbrakehandleoff" Vehicle OneOff Press Brakes;
    TrainBrakeEmergency "trainbrakeemergency" Vehicle OneOff Press Brakes;
    TrainBrakeBasePressureIncrease "trainbrakebasepressureincrease" Vehicle OneOff Repeat Brakes;
    TrainBrakeBasePressureDecrease "trainbrakebasepressuredecrease" Vehicle OneOff Repeat Brakes;
    TrainBrakeBasePressureReset "trainbrakebasepressurereset" Vehicle OneOff Press Brakes;
    TrainBrakeOperationToggle "trainbrakeoperationtoggle" Vehicle OneOff Press Brakes;
    ManualBrakeIncrease "manualbrakeincrease" Vehicle OneOff Repeat Brakes;
    ManualBrakeDecrease "manualbrakedecrease" Vehicle OneOff Repeat Brakes;
    AlarmChainToggle "alarmchaintoggle" Vehicle OneOff Press Brakes;
    AlarmChainEnable "alarmchainenable" Vehicle OneOff Press Brakes;
    AlarmChainDisable "alarmchaindisable" Vehicle OneOff Press Brakes;
    WheelSpinBrakeActivate "wheelspinbrakeactivate" Vehicle OneOff Hold Brakes;
    SandboxActivate "sandboxactivate" Vehicle OneOff Hold Brakes;
    AutoSandboxToggle "autosandboxtoggle" Vehicle OneOff Press Brakes;
    AutoSandboxActivate "autosandboxactivate" Vehicle OneOff Press Brakes;
    AutoSandboxDeactivate "autosandboxdeactivate" Vehicle OneOff Press Brakes;
    ReverserIncrease "reverserincrease" Vehicle OneOff Press Controllers;
    ReverserDecrease "reverserdecrease" Vehicle OneOff Press Controllers;
    ReverserForwardHigh "reverserforwardhigh" Vehicle OneOff Press Controllers;
    ReverserForward "reverserforward" Vehicle OneOff Hold Controllers;
    ReverserNeutral "reverserneutral" Vehicle OneOff Hold Controllers;
    ReverserBackward "reverserbackward" Vehicle OneOff Hold Controllers;
    WaterPumpBreakerToggle "waterpumpbreakertoggle" Vehicle OneOff Press Engine;
    WaterPumpBreakerClose "waterpumpbreakerclose" Vehicle OneOff Press Engine;
    WaterPumpBreakerOpen "waterpumpbreakeropen" Vehicle OneOff Press Engine;
    WaterPumpToggle "waterpumptoggle" Vehicle OneOff Hold Engine;
    WaterPumpEnable "waterpumpenable" Vehicle OneOff Hold Engine;
    WaterPumpDisable "waterpumpdisable" Vehicle OneOff Press Engine;
    WaterHeaterBreakerToggle "waterheaterbreakertoggle" Vehicle OneOff Press Engine;
    WaterHeaterBreakerClose "waterheaterbreakerclose" Vehicle OneOff Press Engine;
    WaterHeaterBreakerOpen "waterheaterbreakeropen" Vehicle OneOff Press Engine;
    WaterHeaterToggle "waterheatertoggle" Vehicle OneOff Press Engine;
    WaterHeaterEnable "waterheaterenable" Vehicle OneOff Press Engine;
    WaterHeaterDisable "waterheaterdisable" Vehicle OneOff Press Engine;
    WaterCircuitsLinkToggle "watercircuitslinktoggle" Vehicle OneOff Press Engine;
    WaterCircuitsLinkEnable "watercircuitslinkenable" Vehicle OneOff Press Engine;
    WaterCircuitsLinkDisable "watercircuitslinkdisable" Vehicle OneOff Press Engine;
    FuelPumpToggle "fuelpumptoggle" Vehicle OneOff Hold Engine;
    FuelPumpEnable "fuelpumpenable" Vehicle OneOff Hold Engine;
    FuelPumpDisable "fuelpumpdisable" Vehicle OneOff Press Engine;
    OilPumpToggle "oilpumptoggle" Vehicle OneOff Hold Engine;
    OilPumpEnable "oilpumpenable" Vehicle OneOff Hold Engine;
    OilPumpDisable "oilpumpdisable" Vehicle OneOff Press Engine;
    LineBreakerToggle "linebreakertoggle" Vehicle OneOff Hold Power;
    LineBreakerOpen "linebreakeropen" Vehicle OneOff Hold Power;
    LineBreakerClose "linebreakerclose" Vehicle OneOff Hold Power;
    ConverterToggle "convertertoggle" Vehicle OneOff Hold Power;
    ConverterEnable "converterenable" Vehicle OneOff Hold Power;
    ConverterDisable "converterdisable" Vehicle OneOff Hold Power;
    ConverterToggleLocal "convertertogglelocal" Vehicle OneOff Press Power;
    ConverterOverloadRelayReset "converteroverloadrelayreset" Vehicle OneOff Hold Power;
    CompressorToggle "compressortoggle" Vehicle OneOff Hold Power;
    CompressorEnable "compressorenable" Vehicle OneOff Hold Power;
    CompressorDisable "compressordisable" Vehicle OneOff Hold Power;
    CompressorToggleLocal "compressortogglelocal" Vehicle OneOff Press Power;
    CompressorPresetActivateNext "compressorpresetactivatenext" Vehicle OneOff Hold Power;
    CompressorPresetActivatePrevious "compressorpresetactivateprevious" Vehicle OneOff Press Power;
    CompressorPresetActivateDefault "compressorpresetactivatedefault" Vehicle OneOff Press Power;
    MotorOverloadRelayThresholdToggle "motoroverloadrelaythresholdtoggle" Vehicle OneOff Press Power;
    MotorOverloadRelayThresholdSetLow "motoroverloadrelaythresholdsetlow" Vehicle OneOff Press Power;
    MotorOverloadRelayThresholdSetHigh "motoroverloadrelaythresholdsethigh" Vehicle OneOff Press Power;
    MotorOverloadRelayReset "motoroverloadrelayreset" Vehicle OneOff Hold Power;
    UniversalRelayReset1 "universalrelayreset1" Vehicle OneOff Hold Power;
    UniversalRelayReset2 "universalrelayreset2" Vehicle OneOff Hold Power;
    UniversalRelayReset3 "universalrelayreset3" Vehicle OneOff Hold Power;
    NotchingRelayToggle "notchingrelaytoggle" Vehicle OneOff Press Controllers;
    EpBrakeControlToggle "epbrakecontroltoggle" Vehicle OneOff Hold Brakes;
    EpBrakeControlEnable "epbrakecontrolenable" Vehicle OneOff Press Brakes;
    EpBrakeControlDisable "epbrakecontroldisable" Vehicle OneOff Press Brakes;
    TrainBrakeOperationModeIncrease "trainbrakeoperationmodeincrease" Vehicle OneOff Press Brakes;
    TrainBrakeOperationModeDecrease "trainbrakeoperationmodedecrease" Vehicle OneOff Press Brakes;
    BrakeActingSpeedIncrease "brakeactingspeedincrease" Vehicle OneOff Press Brakes;
    BrakeActingSpeedDecrease "brakeactingspeeddecrease" Vehicle OneOff Press Brakes;
    BrakeActingSpeedSetCargo "brakeactingspeedsetcargo" Vehicle OneOff Press Brakes;
    BrakeActingSpeedSetPassenger "brakeactingspeedsetpassenger" Vehicle OneOff Press Brakes;
    BrakeActingSpeedSetRapid "brakeactingspeedsetrapid" Vehicle OneOff Press Brakes;
    BrakeLoadCompensationIncrease "brakeloadcompensationincrease" Vehicle OneOff Press Brakes;
    BrakeLoadCompensationDecrease "brakeloadcompensationdecrease" Vehicle OneOff Press Brakes;
    MuBrakingIndicatorToggle "mubrakingindicatortoggle" Vehicle OneOff Press Brakes;
    AlerterAcknowledge "alerteracknowledge" Vehicle OneOff Hold Safety;
    CabSignalAcknowledge "cabsignalacknowledge" Vehicle OneOff Hold Safety;
    HornLowActivate "hornlowactivate" Vehicle OneOff Hold Safety;
    HornHighActivate "hornhighactivate" Vehicle OneOff Hold Safety;
    WhistleActivate "whistleactivate" Vehicle OneOff Hold Safety;
    RadioToggle "radiotoggle" Vehicle OneOff Press Radio;
    RadioEnable "radioenable" Vehicle OneOff Hold Radio;
    RadioDisable "radiodisable" Vehicle OneOff Hold Radio;
    RadioChannelIncrease "radiochannelincrease" Vehicle OneOff Hold Radio;
    RadioChannelDecrease "radiochanneldecrease" Vehicle OneOff Hold Radio;
    RadioChannelSet "radiochannelset" Vehicle OneOff Value Radio;
    RadioStopSend "radiostopsend" Vehicle OneOff Hold Safety;
    RadioStopEnable "radiostopenable" Vehicle OneOff Press Safety;
    RadioStopDisable "radiostopdisable" Vehicle OneOff Press Safety;
    RadioStopTest "radiostoptest" Vehicle OneOff Hold Safety;
    RadioCall1Send "radiocall1send" Vehicle OneOff Hold Radio;
    RadioCall3Send "radiocall3send" Vehicle OneOff Hold Radio;
    RadioVolumeIncrease "radiovolumeincrease" Vehicle OneOff Hold Radio;
    RadioVolumeDecrease "radiovolumedecrease" Vehicle OneOff Hold Radio;
    RadioVolumeSet "radiovolumeset" Vehicle OneOff Value Radio;
    RadioFuseToggle "radiofusetoggle" Vehicle OneOff Press Radio;
    RadioFuseEnable "radiofuseenable" Vehicle OneOff Hold Radio;
    RadioFuseDisable "radiofusedisable" Vehicle OneOff Hold Radio;
    CabChangeForward "cabchangeforward" Vehicle OneOff Press View;
    CabChangeBackward "cabchangebackward" Vehicle OneOff Press View;
    ModernLightDimmerDecrease "modernlightdimmerdecrease" Vehicle OneOff Press Lights;
    ModernLightDimmerIncrease "modernlightdimmerincrease" Vehicle OneOff Press Lights;
    ViewTurn "viewturn" Entity OneOff Value View;
    MoveHorizontal "movehorizontal" Entity OneOff Value View;
    MoveHorizontalFast "movehorizontalfast" Entity OneOff Value View;
    MoveVertical "movevertical" Entity OneOff Value View;
    MoveVerticalFast "moveverticalfast" Entity OneOff Value View;
    MoveLeft "moveleft" Entity OneOff Hold View;
    MoveRight "moveright" Entity OneOff Hold View;
    MoveForward "moveforward" Entity OneOff Hold View;
    MoveBack "moveback" Entity OneOff Hold View;
    MoveUp "moveup" Entity OneOff Hold View;
    MoveDown "movedown" Entity OneOff Hold View;
    NearestCarCouplingIncrease "nearestcarcouplingincrease" Vehicle OneOff Press Couplers;
    NearestCarCouplingDisconnect "nearestcarcouplingdisconnect" Vehicle OneOff Press Couplers;
    NearestCarCouplerAdapterAttach "nearestcarcoupleradapterattach" Vehicle OneOff Press Couplers;
    NearestCarCouplerAdapterRemove "nearestcarcoupleradapterremove" Vehicle OneOff Press Couplers;
    OccupiedCarCouplingDisconnect "occupiedcarcouplingdisconnect" Vehicle OneOff Hold Couplers;
    OccupiedCarCouplingDisconnectBack "occupiedcarcouplingdisconnectback" Vehicle OneOff Hold Couplers;
    DoorToggleLeft "doortoggleleft" Vehicle OneOff Hold Doors;
    DoorToggleRight "doortoggleright" Vehicle OneOff Hold Doors;
    DoorPermitLeft "doorpermitleft" Vehicle OneOff Hold Doors;
    DoorPermitRight "doorpermitright" Vehicle OneOff Hold Doors;
    DoorPermitPresetActivateNext "doorpermitpresetactivatenext" Vehicle OneOff Press Doors;
    DoorPermitPresetActivatePrevious "doorpermitpresetactivateprevious" Vehicle OneOff Press Doors;
    DoorOpenLeft "dooropenleft" Vehicle OneOff Hold Doors;
    DoorOpenRight "dooropenright" Vehicle OneOff Hold Doors;
    DoorOpenAll "dooropenall" Vehicle OneOff Hold Doors;
    DoorCloseLeft "doorcloseleft" Vehicle OneOff Hold Doors;
    DoorCloseRight "doorcloseright" Vehicle OneOff Hold Doors;
    DoorCloseAll "doorcloseall" Vehicle OneOff Hold Doors;
    DoorStepToggle "doorsteptoggle" Vehicle OneOff Hold Doors;
    DoorModeToggle "doormodetoggle" Vehicle OneOff Press Doors;
    MirrorsToggle "mirrorstoggle" Vehicle OneOff Press Doors;
    DepartureAnnounce "departureannounce" Vehicle OneOff Hold Safety;
    DoorLockToggle "doorlocktoggle" Vehicle OneOff Press Doors;
    PantographCompressorValveToggle "pantographcompressorvalvetoggle" Vehicle OneOff Press Pantographs;
    PantographCompressorValveEnable "pantographcompressorvalveenable" Vehicle OneOff Press Pantographs;
    PantographCompressorValveDisable "pantographcompressorvalvedisable" Vehicle OneOff Press Pantographs;
    PantographCompressorActivate "pantographcompressoractivate" Vehicle OneOff Repeat Pantographs;
    PantographToggleFront "pantographtogglefront" Vehicle OneOff Hold Pantographs;
    PantographToggleRear "pantographtogglerear" Vehicle OneOff Hold Pantographs;
    PantographRaiseFront "pantographraisefront" Vehicle OneOff Hold Pantographs;
    PantographRaiseRear "pantographraiserear" Vehicle OneOff Hold Pantographs;
    PantographLowerFront "pantographlowerfront" Vehicle OneOff Hold Pantographs;
    PantographLowerRear "pantographlowerrear" Vehicle OneOff Hold Pantographs;
    PantographLowerAll "pantographlowerall" Vehicle OneOff Press Pantographs;
    PantographSelectNext "pantographselectnext" Vehicle OneOff Press Pantographs;
    PantographSelectPrevious "pantographselectprevious" Vehicle OneOff Press Pantographs;
    PantographToggleSelected "pantographtoggleselected" Vehicle OneOff Hold Pantographs;
    PantographRaiseSelected "pantographraiseselected" Vehicle OneOff Hold Pantographs;
    PantographLowerSelected "pantographlowerselected" Vehicle OneOff Hold Pantographs;
    PantographValvesUpdate "pantographvalvesupdate" Vehicle OneOff Hold Pantographs;
    PantographValvesOff "pantographvalvesoff" Vehicle OneOff Hold Pantographs;
    HeatingToggle "heatingtoggle" Vehicle OneOff Hold Extras;
    HeatingEnable "heatingenable" Vehicle OneOff Hold Extras;
    HeatingDisable "heatingdisable" Vehicle OneOff Hold Extras;
    LightsPresetActivateNext "lightspresetactivatenext" Vehicle OneOff Press Lights;
    LightsPresetActivatePrevious "lightspresetactivateprevious" Vehicle OneOff Press Lights;
    HeadlightToggleLeft "headlighttoggleleft" Vehicle OneOff Press Lights;
    HeadlightEnableLeft "headlightenableleft" Vehicle OneOff Press Lights;
    HeadlightDisableLeft "headlightdisableleft" Vehicle OneOff Press Lights;
    HeadlightToggleRight "headlighttoggleright" Vehicle OneOff Press Lights;
    HeadlightEnableRight "headlightenableright" Vehicle OneOff Press Lights;
    HeadlightDisableRight "headlightdisableright" Vehicle OneOff Press Lights;
    HeadlightToggleUpper "headlighttoggleupper" Vehicle OneOff Press Lights;
    HeadlightEnableUpper "headlightenableupper" Vehicle OneOff Press Lights;
    HeadlightDisableUpper "headlightdisableupper" Vehicle OneOff Press Lights;
    RedMarkerToggleLeft "redmarkertoggleleft" Vehicle OneOff Press Lights;
    RedMarkerEnableLeft "redmarkerenableleft" Vehicle OneOff Press Lights;
    RedMarkerDisableLeft "redmarkerdisableleft" Vehicle OneOff Press Lights;
    RedMarkerToggleRight "redmarkertoggleright" Vehicle OneOff Press Lights;
    RedMarkerEnableRight "redmarkerenableright" Vehicle OneOff Press Lights;
    RedMarkerDisableRight "redmarkerdisableright" Vehicle OneOff Press Lights;
    HeadlightToggleRearLeft "headlighttogglerearleft" Vehicle OneOff Press Lights;
    HeadlightEnableRearLeft "headlightenablerearleft" Vehicle OneOff Press Lights;
    HeadlightDisableRearLeft "headlightdisablerearleft" Vehicle OneOff Press Lights;
    HeadlightToggleRearRight "headlighttogglerearright" Vehicle OneOff Press Lights;
    HeadlightEnableRearRight "headlightenablerearright" Vehicle OneOff Press Lights;
    HeadlightDisableRearRight "headlightdisablerearright" Vehicle OneOff Press Lights;
    HeadlightToggleRearUpper "headlighttogglerearupper" Vehicle OneOff Press Lights;
    HeadlightEnableRearUpper "headlightenablerearupper" Vehicle OneOff Press Lights;
    HeadlightDisableRearUpper "headlightdisablerearupper" Vehicle OneOff Press Lights;
    RedMarkerToggleRearLeft "redmarkertogglerearleft" Vehicle OneOff Press Lights;
    RedMarkerEnableRearLeft "redmarkerenablerearleft" Vehicle OneOff Press Lights;
    RedMarkerDisableRearLeft "redmarkerdisablerearleft" Vehicle OneOff Press Lights;
    RedMarkerToggleRearRight "redmarkertogglerearright" Vehicle OneOff Press Lights;
    RedMarkerEnableRearRight "redmarkerenablerearright" Vehicle OneOff Press Lights;
    RedMarkerDisableRearRight "redmarkerdisablerearright" Vehicle OneOff Press Lights;
    RedMarkersToggle "redmarkerstoggle" Vehicle OneOff Press Lights;
    EndSignalsToggle "endsignalstoggle" Vehicle OneOff Press Lights;
    HeadlightsDimToggle "headlightsdimtoggle" Vehicle OneOff Press Lights;
    HeadlightsDimEnable "headlightsdimenable" Vehicle OneOff Press Lights;
    HeadlightsDimDisable "headlightsdimdisable" Vehicle OneOff Press Lights;
    MotorConnectorsOpen "motorconnectorsopen" Vehicle OneOff Hold Power;
    MotorConnectorsClose "motorconnectorsclose" Vehicle OneOff Press Power;
    MotorDisconnect "motordisconnect" Vehicle OneOff Press Power;
    InteriorLightToggle "interiorlighttoggle" Vehicle OneOff Press Lights;
    InteriorLightEnable "interiorlightenable" Vehicle OneOff Press Lights;
    InteriorLightDisable "interiorlightdisable" Vehicle OneOff Press Lights;
    InteriorLightDimToggle "interiorlightdimtoggle" Vehicle OneOff Press Lights;
    InteriorLightDimEnable "interiorlightdimenable" Vehicle OneOff Press Lights;
    InteriorLightDimDisable "interiorlightdimdisable" Vehicle OneOff Press Lights;
    CompartmentLightsToggle "compartmentlightstoggle" Vehicle OneOff Hold Lights;
    CompartmentLightsEnable "compartmentlightsenable" Vehicle OneOff Hold Lights;
    CompartmentLightsDisable "compartmentlightsdisable" Vehicle OneOff Hold Lights;
    InstrumentLightToggle "instrumentlighttoggle" Vehicle OneOff Press Lights;
    InstrumentLightEnable "instrumentlightenable" Vehicle OneOff Press Lights;
    InstrumentLightDisable "instrumentlightdisable" Vehicle OneOff Press Lights;
    DashboardLightToggle "dashboardlighttoggle" Vehicle OneOff Press Lights;
    DashboardLightEnable "dashboardlightenable" Vehicle OneOff Press Lights;
    DashboardLightDisable "dashboardlightdisable" Vehicle OneOff Press Lights;
    TimetableLightToggle "timetablelighttoggle" Vehicle OneOff Press Lights;
    TimetableLightEnable "timetablelightenable" Vehicle OneOff Press Lights;
    TimetableLightDisable "timetablelightdisable" Vehicle OneOff Press Lights;
    GenericToggle0 "generictoggle0" Vehicle OneOff Hold Extras;
    GenericToggle1 "generictoggle1" Vehicle OneOff Hold Extras;
    GenericToggle2 "generictoggle2" Vehicle OneOff Hold Extras;
    GenericToggle3 "generictoggle3" Vehicle OneOff Hold Extras;
    GenericToggle4 "generictoggle4" Vehicle OneOff Hold Extras;
    GenericToggle5 "generictoggle5" Vehicle OneOff Hold Extras;
    GenericToggle6 "generictoggle6" Vehicle OneOff Hold Extras;
    GenericToggle7 "generictoggle7" Vehicle OneOff Hold Extras;
    GenericToggle8 "generictoggle8" Vehicle OneOff Hold Extras;
    GenericToggle9 "generictoggle9" Vehicle OneOff Hold Extras;
    GenericToggle10 "generictoggle10" Vehicle OneOff Hold Extras;
    GenericToggle11 "generictoggle11" Vehicle OneOff Hold Extras;
    GenericToggle12 "generictoggle12" Vehicle OneOff Hold Extras;
    GenericToggle13 "generictoggle13" Vehicle OneOff Hold Extras;
    GenericToggle14 "generictoggle14" Vehicle OneOff Hold Extras;
    GenericToggle15 "generictoggle15" Vehicle OneOff Hold Extras;
    GenericToggle16 "generictoggle16" Vehicle OneOff Hold Extras;
    GenericToggle17 "generictoggle17" Vehicle OneOff Hold Extras;
    GenericToggle18 "generictoggle18" Vehicle OneOff Hold Extras;
    GenericToggle19 "generictoggle19" Vehicle OneOff Hold Extras;
    GenericToggle20 "generictoggle20" Vehicle OneOff Hold Extras;
    GenericToggle21 "generictoggle21" Vehicle OneOff Hold Extras;
    GenericToggle22 "generictoggle22" Vehicle OneOff Hold Extras;
    GenericToggle23 "generictoggle23" Vehicle OneOff Hold Extras;
    GenericToggle24 "generictoggle24" Vehicle OneOff Hold Extras;
    GenericToggle25 "generictoggle25" Vehicle OneOff Hold Extras;
    GenericToggle26 "generictoggle26" Vehicle OneOff Hold Extras;
    GenericToggle27 "generictoggle27" Vehicle OneOff Hold Extras;
    GenericToggle28 "generictoggle28" Vehicle OneOff Hold Extras;
    GenericToggle29 "generictoggle29" Vehicle OneOff Hold Extras;
    BatteryToggle "batterytoggle" Vehicle OneOff Hold Power;
    BatteryEnable "batteryenable" Vehicle OneOff Hold Power;
    BatteryDisable "batterydisable" Vehicle OneOff Hold Power;
    CabActivationToggle "cabactivationtoggle" Vehicle OneOff Hold Power;
    CabActivationEnable "cabactivationenable" Vehicle OneOff Hold Power;
    CabActivationDisable "cabactivationdisable" Vehicle OneOff Hold Power;
    MotorBlowersToggleFront "motorblowerstogglefront" Vehicle OneOff Hold Power;
    MotorBlowersToggleRear "motorblowerstogglerear" Vehicle OneOff Hold Power;
    MotorBlowersDisableAll "motorblowersdisableall" Vehicle OneOff Hold Power;
    CoolingFansToggle "coolingfanstoggle" Vehicle OneOff Press Engine;
    TempomatToggle "tempomattoggle" Vehicle OneOff Hold SpeedControl;
    SpringBrakeToggle "springbraketoggle" Vehicle OneOff Hold Brakes;
    SpringBrakeEnable "springbrakeenable" Vehicle OneOff Hold Brakes;
    SpringBrakeDisable "springbrakedisable" Vehicle OneOff Hold Brakes;
    SpringBrakeShutoffToggle "springbrakeshutofftoggle" Vehicle OneOff Press Brakes;
    SpringBrakeShutoffEnable "springbrakeshutoffenable" Vehicle OneOff Press Brakes;
    SpringBrakeShutoffDisable "springbrakeshutoffdisable" Vehicle OneOff Press Brakes;
    SpringBrakeRelease "springbrakerelease" Vehicle OneOff Press Brakes;
    DistanceCounterActivate "distancecounteractivate" Vehicle OneOff Hold Extras;
    SpeedControlIncrease "speedcontrolincrease" Vehicle OneOff Hold SpeedControl;
    SpeedControlDecrease "speedcontroldecrease" Vehicle OneOff Hold SpeedControl;
    SpeedControlPowerIncrease "speedcontrolpowerincrease" Vehicle OneOff Hold SpeedControl;
    SpeedControlPowerDecrease "speedcontrolpowerdecrease" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton0 "speedcontrolbutton0" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton1 "speedcontrolbutton1" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton2 "speedcontrolbutton2" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton3 "speedcontrolbutton3" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton4 "speedcontrolbutton4" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton5 "speedcontrolbutton5" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton6 "speedcontrolbutton6" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton7 "speedcontrolbutton7" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton8 "speedcontrolbutton8" Vehicle OneOff Hold SpeedControl;
    SpeedControlButton9 "speedcontrolbutton9" Vehicle OneOff Hold SpeedControl;
    InverterEnable1 "inverterenable1" Vehicle OneOff Hold Power;
    InverterEnable2 "inverterenable2" Vehicle OneOff Hold Power;
    InverterEnable3 "inverterenable3" Vehicle OneOff Hold Power;
    InverterEnable4 "inverterenable4" Vehicle OneOff Hold Power;
    InverterEnable5 "inverterenable5" Vehicle OneOff Hold Power;
    InverterEnable6 "inverterenable6" Vehicle OneOff Hold Power;
    InverterEnable7 "inverterenable7" Vehicle OneOff Hold Power;
    InverterEnable8 "inverterenable8" Vehicle OneOff Hold Power;
    InverterEnable9 "inverterenable9" Vehicle OneOff Hold Power;
    InverterEnable10 "inverterenable10" Vehicle OneOff Hold Power;
    InverterEnable11 "inverterenable11" Vehicle OneOff Hold Power;
    InverterEnable12 "inverterenable12" Vehicle OneOff Hold Power;
    InverterDisable1 "inverterdisable1" Vehicle OneOff Hold Power;
    InverterDisable2 "inverterdisable2" Vehicle OneOff Hold Power;
    InverterDisable3 "inverterdisable3" Vehicle OneOff Hold Power;
    InverterDisable4 "inverterdisable4" Vehicle OneOff Hold Power;
    InverterDisable5 "inverterdisable5" Vehicle OneOff Hold Power;
    InverterDisable6 "inverterdisable6" Vehicle OneOff Hold Power;
    InverterDisable7 "inverterdisable7" Vehicle OneOff Hold Power;
    InverterDisable8 "inverterdisable8" Vehicle OneOff Hold Power;
    InverterDisable9 "inverterdisable9" Vehicle OneOff Hold Power;
    InverterDisable10 "inverterdisable10" Vehicle OneOff Hold Power;
    InverterDisable11 "inverterdisable11" Vehicle OneOff Hold Power;
    InverterDisable12 "inverterdisable12" Vehicle OneOff Hold Power;
    InverterToggle1 "invertertoggle1" Vehicle OneOff Press Power;
    InverterToggle2 "invertertoggle2" Vehicle OneOff Press Power;
    InverterToggle3 "invertertoggle3" Vehicle OneOff Press Power;
    InverterToggle4 "invertertoggle4" Vehicle OneOff Press Power;
    InverterToggle5 "invertertoggle5" Vehicle OneOff Press Power;
    InverterToggle6 "invertertoggle6" Vehicle OneOff Press Power;
    InverterToggle7 "invertertoggle7" Vehicle OneOff Press Power;
    InverterToggle8 "invertertoggle8" Vehicle OneOff Press Power;
    InverterToggle9 "invertertoggle9" Vehicle OneOff Press Power;
    InverterToggle10 "invertertoggle10" Vehicle OneOff Press Power;
    InverterToggle11 "invertertoggle11" Vehicle OneOff Press Power;
    InverterToggle12 "invertertoggle12" Vehicle OneOff Press Power;
    GlobalRadioStop "globalradiostop" Simulation OneOff Press Orders;
    TimeJump "timejump" Simulation OneOff Order Orders;
    TimeJumpLarge "timejumplarge" Simulation OneOff Repeat Debug;
    TimeJumpSmall "timejumpsmall" Simulation OneOff Repeat Debug;
    SetDateTime "setdatetime" Simulation OneOff Order Orders;
    SetWeather "setweather" Simulation OneOff Order Orders;
    SetTemperature "settemperature" Simulation OneOff Order Orders;
    VehicleMoveForwards "vehiclemoveforwards" Vehicle OneOff Repeat Debug;
    VehicleMoveBackwards "vehiclemovebackwards" Vehicle OneOff Repeat Debug;
    VehicleBoost "vehicleboost" Vehicle OneOff Repeat Debug;
    DebugToggle "debugtoggle" Simulation OneOff Press Debug;
    FocusPauseSet "focuspauseset" Simulation OneOff Order Orders;
    PauseToggle "pausetoggle" Simulation OneOff Press Game;
    EnterVehicle "entervehicle" Simulation OneOff Order Orders;
    ResetConsist "resetconsist" Simulation OneOff Order Orders;
    FillCompressor "fillcompressor" Simulation OneOff Order Orders;
    ConsistReleaser "consistreleaser" Simulation OneOff Order Orders;
    QueueEvent "queueevent" Simulation OneOff Order Orders;
    SetLight "setlight" Simulation OneOff Order Orders;
    InsertModel "insertmodel" Simulation OneOff Order Orders;
    DeleteModel "deletemodel" Simulation OneOff Order Orders;
    DynamicMove "dynamicmove" Simulation OneOff Order Orders;
    ConsistTeleport "consistteleport" Simulation OneOff Order Orders;
    PullAlarmChain "pullalarmchain" Simulation OneOff Order Orders;
    SendAiCommand "sendaicommand" Simulation OneOff Order Orders;
    SpawnTrainset "spawntrainset" Simulation OneOff Order Orders;
    DestroyTrainset "destroytrainset" Simulation OneOff Order Orders;
    QuitSimulation "quitsimulation" Simulation OneOff Order Orders;
    WiperSwitchIncrease "wiperswitchincrease" Vehicle OneOff Press Extras;
    WiperSwitchDecrease "wiperswitchdecrease" Vehicle OneOff Press Extras;
    Wiper1SwitchIncrease "wiper1switchincrease" Vehicle OneOff Press Extras;
    Wiper2SwitchIncrease "wiper2switchincrease" Vehicle OneOff Press Extras;
    Wiper3SwitchIncrease "wiper3switchincrease" Vehicle OneOff Press Extras;
    Wiper4SwitchIncrease "wiper4switchincrease" Vehicle OneOff Press Extras;
    Wiper1SwitchDecrease "wiper1switchdecrease" Vehicle OneOff Press Extras;
    Wiper2SwitchDecrease "wiper2switchdecrease" Vehicle OneOff Press Extras;
    Wiper3SwitchDecrease "wiper3switchdecrease" Vehicle OneOff Press Extras;
    Wiper4SwitchDecrease "wiper4switchdecrease" Vehicle OneOff Press Extras;
    Wiper1CutoffToggle "wiper1cutofftoggle" Vehicle OneOff Press Extras;
    Wiper2CutoffToggle "wiper2cutofftoggle" Vehicle OneOff Press Extras;
    Wiper3CutoffToggle "wiper3cutofftoggle" Vehicle OneOff Press Extras;
    Wiper4CutoffToggle "wiper4cutofftoggle" Vehicle OneOff Press Extras;
    Wiper1Handle "wiper1handle" Vehicle OneOff Hold Extras;
    Wiper2Handle "wiper2handle" Vehicle OneOff Hold Extras;
    Wiper3Handle "wiper3handle" Vehicle OneOff Hold Extras;
    Wiper4Handle "wiper4handle" Vehicle OneOff Hold Extras;
    Wiper1HandleSet "wiper1handleset" Vehicle OneOff Value Extras;
    Wiper2HandleSet "wiper2handleset" Vehicle OneOff Value Extras;
    Wiper3HandleSet "wiper3handleset" Vehicle OneOff Value Extras;
    Wiper4HandleSet "wiper4handleset" Vehicle OneOff Value Extras;
    Wiper1ReducerIncrease "wiper1reducerincrease" Vehicle Continuous Repeat Extras;
    Wiper2ReducerIncrease "wiper2reducerincrease" Vehicle Continuous Repeat Extras;
    Wiper3ReducerIncrease "wiper3reducerincrease" Vehicle Continuous Repeat Extras;
    Wiper4ReducerIncrease "wiper4reducerincrease" Vehicle Continuous Repeat Extras;
    Wiper1ReducerDecrease "wiper1reducerdecrease" Vehicle Continuous Repeat Extras;
    Wiper2ReducerDecrease "wiper2reducerdecrease" Vehicle Continuous Repeat Extras;
    Wiper3ReducerDecrease "wiper3reducerdecrease" Vehicle Continuous Repeat Extras;
    Wiper4ReducerDecrease "wiper4reducerdecrease" Vehicle Continuous Repeat Extras;
    Wiper1ReducerSet "wiper1reducerset" Vehicle OneOff Value Extras;
    Wiper2ReducerSet "wiper2reducerset" Vehicle OneOff Value Extras;
    Wiper3ReducerSet "wiper3reducerset" Vehicle OneOff Value Extras;
    Wiper4ReducerSet "wiper4reducerset" Vehicle OneOff Value Extras;
    LightsSet "lightsset" Vehicle OneOff Order Orders;
    FmRadioToggle "fmradiotoggle" Vehicle OneOff Press Radio;
    FmRadioVolumeIncrease "fmradiovolumeincrease" Vehicle OneOff Repeat Radio;
    FmRadioVolumeDecrease "fmradiovolumedecrease" Vehicle OneOff Repeat Radio;
    FmRadioVolumeSet "fmradiovolumeset" Vehicle OneOff Value Radio;
    FmRadioTuneIncrease "fmradiotuneincrease" Vehicle OneOff Repeat Radio;
    FmRadioTuneDecrease "fmradiotunedecrease" Vehicle OneOff Repeat Radio;
    FmRadioTuneSet "fmradiotuneset" Vehicle OneOff Value Radio;
    OilFuelPumpToggle "oilfuelpumptoggle" Vehicle OneOff Press Engine;
    LineBreakerToggleB "linebreakertoggleb" Vehicle OneOff Hold Power;
    LineBreakerOpenB "linebreakeropenb" Vehicle OneOff Hold Power;
    LineBreakerCloseB "linebreakercloseb" Vehicle OneOff Hold Power;
    LineBreakerToggleC "linebreakertogglec" Vehicle OneOff Hold Power;
    LineBreakerOpenC "linebreakeropenc" Vehicle OneOff Hold Power;
    LineBreakerCloseC "linebreakerclosec" Vehicle OneOff Hold Power;
    RepairCoupler "repaircoupler" Simulation OneOff Order Orders;
    GenericSet0 "genericset0" Vehicle OneOff Value Extras;
    GenericSet1 "genericset1" Vehicle OneOff Value Extras;
    GenericSet2 "genericset2" Vehicle OneOff Value Extras;
    GenericSet3 "genericset3" Vehicle OneOff Value Extras;
    GenericSet4 "genericset4" Vehicle OneOff Value Extras;
    GenericSet5 "genericset5" Vehicle OneOff Value Extras;
    GenericSet6 "genericset6" Vehicle OneOff Value Extras;
    GenericSet7 "genericset7" Vehicle OneOff Value Extras;
    GenericSet8 "genericset8" Vehicle OneOff Value Extras;
    GenericSet9 "genericset9" Vehicle OneOff Value Extras;
    GenericSet10 "genericset10" Vehicle OneOff Value Extras;
    GenericSet11 "genericset11" Vehicle OneOff Value Extras;
    GenericSet12 "genericset12" Vehicle OneOff Value Extras;
    GenericSet13 "genericset13" Vehicle OneOff Value Extras;
    GenericSet14 "genericset14" Vehicle OneOff Value Extras;
    GenericSet15 "genericset15" Vehicle OneOff Value Extras;
    GenericSet16 "genericset16" Vehicle OneOff Value Extras;
    GenericSet17 "genericset17" Vehicle OneOff Value Extras;
    GenericSet18 "genericset18" Vehicle OneOff Value Extras;
    GenericSet19 "genericset19" Vehicle OneOff Value Extras;
    GenericSet20 "genericset20" Vehicle OneOff Value Extras;
    GenericSet21 "genericset21" Vehicle OneOff Value Extras;
    GenericSet22 "genericset22" Vehicle OneOff Value Extras;
    GenericSet23 "genericset23" Vehicle OneOff Value Extras;
    GenericSet24 "genericset24" Vehicle OneOff Value Extras;
    GenericSet25 "genericset25" Vehicle OneOff Value Extras;
    GenericSet26 "genericset26" Vehicle OneOff Value Extras;
    GenericSet27 "genericset27" Vehicle OneOff Value Extras;
    GenericSet28 "genericset28" Vehicle OneOff Value Extras;
    GenericSet29 "genericset29" Vehicle OneOff Value Extras;
    TractionModeToggle "tractionmodetoggle" Vehicle OneOff Press Engine;
    TractionModeCatenary "tractionmodecatenary" Vehicle OneOff Press Engine;
    TractionModeGenset "tractionmodegenset" Vehicle OneOff Press Engine;
    GensetToggle "gensettoggle" Vehicle OneOff Hold Engine;
    GensetEnable "gensetenable" Vehicle OneOff Hold Engine;
    GensetDisable "gensetdisable" Vehicle OneOff Hold Engine;
    FlashlightToggle "flashlighttoggle" Entity OneOff Press View;
    SnapshotSave "snapshotsave" Simulation OneOff Press Debug;
    EtcsDmi "etcsdmi" Vehicle OneOff Order Orders;
    EmergencyMotorsToggle "emergencymotorstoggle" Vehicle OneOff Press Power;
    EmergencyExcitationToggle "emergencyexcitationtoggle" Vehicle OneOff Press Engine;
    CoolingAutomaticToggle "coolingautomatictoggle" Vehicle OneOff Press Engine;
    WaterShuttersToggle "watershutterstoggle" Vehicle OneOff Press Engine;
    OilShuttersToggle "oilshutterstoggle" Vehicle OneOff Press Engine;
    RadiatorFanToggle "radiatorfantoggle" Vehicle OneOff Press Engine;
    // from here on RuSzyna's own: the steam locomotive, which the original has no controls for
    SteamBlowerIncrease "steamblowerincrease" Vehicle OneOff Repeat Engine;
    SteamBlowerDecrease "steamblowerdecrease" Vehicle OneOff Repeat Engine;
    SteamBlowerSet "steamblowerset" Vehicle OneOff Value Engine;
    SteamDampersIncrease "steamdampersincrease" Vehicle OneOff Repeat Engine;
    SteamDampersDecrease "steamdampersdecrease" Vehicle OneOff Repeat Engine;
    SteamDampersSet "steamdampersset" Vehicle OneOff Value Engine;
    SteamFireDoorIncrease "steamfiredoorincrease" Vehicle OneOff Repeat Engine;
    SteamFireDoorDecrease "steamfiredoordecrease" Vehicle OneOff Repeat Engine;
    SteamFireDoorSet "steamfiredoorset" Vehicle OneOff Value Engine;
    SteamFiringIncrease "steamfiringincrease" Vehicle OneOff Repeat Engine;
    SteamFiringDecrease "steamfiringdecrease" Vehicle OneOff Repeat Engine;
    SteamFiringSet "steamfiringset" Vehicle OneOff Value Engine;
    SteamLiveInjectorIncrease "steamliveinjectorincrease" Vehicle OneOff Repeat Engine;
    SteamLiveInjectorDecrease "steamliveinjectordecrease" Vehicle OneOff Repeat Engine;
    SteamLiveInjectorSet "steamliveinjectorset" Vehicle OneOff Value Engine;
    SteamExhaustInjectorIncrease "steamexhaustinjectorincrease" Vehicle OneOff Repeat Engine;
    SteamExhaustInjectorDecrease "steamexhaustinjectordecrease" Vehicle OneOff Repeat Engine;
    SteamExhaustInjectorSet "steamexhaustinjectorset" Vehicle OneOff Value Engine;
    SteamBlowdownIncrease "steamblowdownincrease" Vehicle OneOff Repeat Engine;
    SteamBlowdownDecrease "steamblowdowndecrease" Vehicle OneOff Repeat Engine;
    SteamBlowdownSet "steamblowdownset" Vehicle OneOff Value Engine;
    SteamCocksToggle "steamcockstoggle" Vehicle OneOff Press Engine;
    SteamCocksEnable "steamcocksenable" Vehicle OneOff Press Engine;
    SteamCocksDisable "steamcocksdisable" Vehicle OneOff Press Engine;
    SteamRakeActivate "steamrakeactivate" Vehicle OneOff Hold Engine;
    SteamFiremanToggle "steamfiremantoggle" Vehicle OneOff Press Engine;
    SteamFiremanEnable "steamfiremanenable" Vehicle OneOff Press Engine;
    SteamFiremanDisable "steamfiremandisable" Vehicle OneOff Press Engine;
}

impl Command {
    /// The fixed properties of the command.
    pub fn info(self) -> &'static CommandInfo {
        &INFO[self as usize]
    }

    /// The stable name, as binding files and scripts write it.
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// The command of a name. `trainsetmove`, the second name of `dynamicmove` in the C++, is known too.
    pub fn from_name(name: &str) -> Option<Self> {
        if name == "trainsetmove" {
            return Some(Command::DynamicMove);
        }
        Self::ALL.iter().copied().find(|c| c.name() == name)
    }

    /// The number of the command, for the network.
    pub fn id(self) -> u16 {
        self as u16
    }

    /// The command of a number.
    pub fn from_id(id: u16) -> Option<Self> {
        Self::ALL.get(usize::from(id)).copied()
    }

    /// Name and description for the player.
    pub fn text(self, language: Language) -> Text {
        crate::command_text::command_text(self).in_language(language)
    }

    /// The command which goes all the way at once, given for this one while Shift is held.
    pub fn fast(self) -> Option<Self> {
        Some(match self {
            Command::MasterControllerIncrease => Command::MasterControllerIncreaseFast,
            Command::MasterControllerDecrease => Command::MasterControllerDecreaseFast,
            Command::SecondControllerIncrease => Command::SecondControllerIncreaseFast,
            Command::SecondControllerDecrease => Command::SecondControllerDecreaseFast,
            Command::IndependentBrakeIncrease => Command::IndependentBrakeIncreaseFast,
            Command::IndependentBrakeDecrease => Command::IndependentBrakeDecreaseFast,
            _ => return None,
        })
    }

    /// The number of the universal cab control a click on it toggles.
    pub fn universal_index(self) -> Option<u8> {
        let index = self.id().checked_sub(Command::GenericToggle0.id())?;
        u8::try_from(index).ok().filter(|i| *i < 30)
    }

    /// The command which toggles a universal control, and the one which sets its position.
    pub fn universal(index: u8) -> Option<(Self, Self)> {
        if index >= 30 {
            return None;
        }
        let of = |first: Command| Self::from_id(first.id() + u16::from(index));
        Some((of(Command::GenericToggle0)?, of(Command::GenericSet0)?))
    }
}

/// By name in text formats, by number in binary ones.
impl Serialize for Command {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            serializer.serialize_str(self.name())
        } else {
            serializer.serialize_u16(self.id())
        }
    }
}

impl<'de> Deserialize<'de> for Command {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if deserializer.is_human_readable() {
            let name = String::deserialize(deserializer)?;
            Self::from_name(&name).ok_or_else(|| D::Error::custom(format!("unknown command \"{name}\"")))
        } else {
            let id = u16::deserialize(deserializer)?;
            Self::from_id(id).ok_or_else(|| D::Error::custom(format!("unknown command number {id}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_lead_back() {
        let names: HashSet<_> = Command::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), Command::ALL.len());
        for (number, command) in Command::ALL.iter().enumerate() {
            assert_eq!(usize::from(command.id()), number);
            assert_eq!(Command::from_id(command.id()), Some(*command));
            assert_eq!(Command::from_name(command.name()), Some(*command));
            assert_eq!(format!("{command:?}").to_lowercase(), command.name());
        }
        assert_eq!(Command::from_id(Command::ALL.len() as u16), None);
        assert_eq!(Command::from_name("trainsetmove"), Some(Command::DynamicMove));
        assert_eq!(Command::from_name("nosuchcommand"), None);
    }

    /// The numbers MaSzyna sends over the network, at the start, in the middle and at the end of the list.
    #[test]
    fn numbers_are_those_of_the_cpp() {
        assert_eq!(Command::AiDriverEnable.id(), 0);
        assert_eq!(Command::RadiatorFanToggle.id(), 476);
        // and those of our own after them, all of the steam locomotive
        let own = &Command::ALL[477..];
        assert_eq!(own.len(), 28);
        assert!(own.iter().all(|command| command.name().starts_with("steam")));
    }

    #[test]
    fn only_the_brakes_and_the_reducers_of_the_wipers_are_continuous() {
        let continuous: Vec<_> = Command::ALL
            .iter()
            .filter(|c| c.info().mode == Mode::Continuous)
            .collect();
        assert_eq!(
            continuous,
            [
                &Command::IndependentBrakeIncrease,
                &Command::IndependentBrakeDecrease,
                &Command::TrainBrakeIncrease,
                &Command::TrainBrakeDecrease,
                &Command::Wiper1ReducerIncrease,
                &Command::Wiper2ReducerIncrease,
                &Command::Wiper3ReducerIncrease,
                &Command::Wiper4ReducerIncrease,
                &Command::Wiper1ReducerDecrease,
                &Command::Wiper2ReducerDecrease,
                &Command::Wiper3ReducerDecrease,
                &Command::Wiper4ReducerDecrease,
            ]
        );
    }

    #[test]
    fn universals() {
        assert_eq!(Command::GenericToggle29.universal_index(), Some(29));
        assert_eq!(Command::BatteryToggle.universal_index(), None);
        assert_eq!(Command::TimetableLightDisable.universal_index(), None);
        assert_eq!(
            Command::universal(7),
            Some((Command::GenericToggle7, Command::GenericSet7))
        );
        assert_eq!(Command::universal(30), None);
    }
}
