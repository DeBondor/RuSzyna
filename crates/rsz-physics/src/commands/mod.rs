// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (the operations of physics::Vehicle)
//! Everything the cab, the driver, a scenery and the network can do to a vehicle.
//!
//! The original calls some 140 methods of `physics::Vehicle` from all over the program. Here each is one
//! [`VehicleCommand`], and [`crate::Fleet::command`] is the only way in, so that a session over the network can send
//! exactly what the cab did. The names are those of the original.
//!
//! - `mod.rs`: the commands and their errors,
//! - [`entry`]: which function does which command,
//! - [`relay`]: how a command goes along the train (`SendCtrlToNext`), and what waits in a vehicle,
//! - [`wire`]: the commands of the control cable, which also have names in the scenery files,
//! - [`run`]: what a vehicle does with one of those (`RunCommand`).

pub mod entry;
pub mod relay;
pub mod run;
pub mod wire;

use std::borrow::Cow;

use glam::DVec3;
use rsz_brakes::{BrakeDelays, OperatingModes};
use rsz_core::{End, VehicleId};
use rsz_dynamics::road_motion::Demand;
use rsz_protection::Telegram;
use rsz_protection::etcs::{DriverRequest, EtcsMessage};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::cab::state::Odometer;
use crate::diesel::steam::SteamLever;
use crate::types::{
    CoolingSwitchKind, DerailReason, Faults, Horns, LampSet, Operation, Relays, Scope, Side, TractionMode,
};

pub use relay::PendingCommand;
pub use wire::{WireCommand, parse_wire_command};

/// Why a command wasn't even tried.
#[derive(Clone, Debug, Error, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandError {
    /// No vehicle has this id, or it was removed.
    #[error("there is no vehicle {}", .0.index())]
    NoVehicle(VehicleId),
    /// A number which isn't finite, or an index past the end. What it is.
    #[error("the {0} is out of range")]
    OutOfRange(Cow<'static, str>),
}

/// What came of a command: whether it did something, as the `bool` the methods of the original give back.
pub type CommandResult = Result<bool, CommandError>;

/// An operation on a vehicle.
///
/// `on` is the state asked for and `scope` how far along the train it goes (`Notify` of the original, usually the whole
/// consist).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(
    missing_docs,
    reason = "the fields say what they are, by the units and the words of the variants"
)]
pub enum VehicleCommand {
    // ---- the controllers (B) ----
    /// The master controller up by so many notches; 1 a notch, 2 as fast as it goes.
    IncMainCtrl { speed: i32 },
    /// The master controller down.
    DecMainCtrl { speed: i32 },
    /// The second controller up.
    IncScndCtrl { speed: i32 },
    /// The second controller down.
    DecScndCtrl { speed: i32 },
    /// The master controller straight to a position; one outside its range is refused.
    SetMainCtrlPos { position: i32 },
    /// The second controller straight to a position.
    SetScndCtrlPos { position: i32 },
    /// An analogue master controller \[0 to 1\].
    SetAnPos { position: f64 },
    /// An analogue integrated controller \[0 to 1\].
    SetEimicAnalog { position: f64 },
    /// The shunting mode.
    ShuntMode { on: bool },
    /// The automatic start.
    AutoRelaySwitch { on: bool },
    /// The speed control.
    SpeedCtrlSwitch { on: bool },
    /// A button with a speed of the speed control, by its number.
    SpeedCtrlButton { button: u8 },
    /// The speed to hold up a step.
    SpeedCtrlInc,
    /// The speed to hold down a step.
    SpeedCtrlDec,
    /// The most power the speed control may use up a step.
    SpeedCtrlPowerInc,
    /// The most power the speed control may use down a step.
    SpeedCtrlPowerDec,
    /// The reverser a step forward.
    DirectionForward,
    /// The reverser a step backward.
    DirectionBackward,

    // ---- the traction circuit (A) ----
    /// The high current of the start by hand, of a camshaft.
    CurrentSwitch { on: bool },
    /// The high threshold of the overload relay.
    MaxCurrentSwitch { on: bool, scope: Scope },
    /// The high current of the automatic start.
    MinCurrentSwitch { on: bool },
    /// The overload relay reset.
    FuseOn { scope: Scope },
    /// Relays reset.
    RelayReset { relays: Relays, scope: Scope },
    /// A universal reset button of the cab, 0 to 2: the relays it resets are in the definition.
    UniversalResetButton { button: u8, scope: Scope },
    /// Damaged motors taken out.
    CutOffEngine,
    /// The line contactors held open, by the switch of the line breaker held in its off position (`lineContactors.ForceOpen`).
    ForceLineContactorsOpen { on: bool },
    /// A part of the motors taken out by its switch.
    EmergencyMotorsSwitch { on: bool },
    /// Where a dual-mode vehicle takes its power from.
    TractionModeSwitch { mode: TractionMode, scope: Scope },
    /// The electrodynamic brake.
    DynamicBrakeSwitch { on: bool },
    /// The controller of the electrodynamic brake up; 1 a notch.
    IncDynamicBrakeLevel { speed: f32 },
    /// The controller of the electrodynamic brake down.
    DecDynamicBrakeLevel { speed: f32 },
    /// The controller of the electrodynamic brake to a position \[0 to 1\].
    DynamicBrakeLevelSet { position: f64 },
    /// The blowers of the motors at an end.
    MotorBlowersSwitch { on: bool, end: End, scope: Scope },
    /// The off button of the blowers of the motors at an end.
    MotorBlowersSwitchOff { on: bool, end: End, scope: Scope },
    /// The fans of the starting resistors run whatever the current.
    SetRVentForceOn { on: bool },
    /// An inverter in or out, by its number.
    SwitchInverter { index: u8, on: bool },

    // ---- the electrics (B) ----
    /// The battery.
    BatterySwitch { on: bool, scope: Scope },
    /// The line breaker.
    MainSwitch { on: bool, scope: Scope },
    /// The converter.
    ConverterSwitch { on: bool, scope: Scope },
    /// The switch of the converter in the vehicle itself, of a converter which has one.
    ConverterLocalSwitch { on: bool },
    /// The overload relay of the converter tripped (`converter.Overload()`); [`Self::RelayReset`] lets it in again.
    ConverterOverload,
    /// The heating of the train.
    HeatingSwitch { on: bool, scope: Scope },
    /// The heating of this vehicle allowed, without its switch (`trainHeating.Allow()`).
    AllowHeating { on: bool },
    /// The generator set.
    GensetSwitch { on: bool, scope: Scope },
    /// The fuel in the tank of the generator set \[l\].
    GensetFuel { litres: f64 },
    /// The valve of the pantograph of an end.
    OperatePantographValve {
        end: End,
        operation: Operation,
        scope: Scope,
    },
    /// The valve of all pantographs.
    OperatePantographsValve { operation: Operation, scope: Scope },
    /// Every pantograph down, as long as it is on.
    DropAllPantographs { on: bool, scope: Scope },
    /// The small compressor which fills the reservoir of the pantographs.
    PantographCompressorSwitch { on: bool },
    /// The cock of the reservoir of the pantographs: to the main reservoir, or to the small compressor
    /// (`ConnectToMainReservoir`).
    PantographsToMainReservoir { on: bool },
    /// The preset of the pantographs chosen in the cab of an end, by its place in the `PantographPresets` of the definition.
    /// Only the choice: the valves are worked by commands of their own.
    SetPantographPreset { end: End, preset: i32 },
    /// The lights of the compartments.
    CompartmentLightsSwitch { on: bool, scope: Scope },
    /// The off button of the lights of the compartments.
    CompartmentLightsSwitchOff { on: bool, scope: Scope },
    /// The switch of the lights, a preset of the definition.
    SetLightsPos { position: i32 },
    /// The lamps lit at an end.
    SetLitLights { end: End, lamps: LampSet },
    /// The dimmer moved by so many positions.
    StepDimmerPosition { step: i32 },
    /// The dimmer to a position.
    SetDimmerPosition { position: i32 },

    // ---- the diesel engine and what belongs to it (C) ----
    /// The fuel pump.
    FuelPumpSwitch { on: bool, scope: Scope },
    /// The off button of the fuel pump.
    FuelPumpSwitchOff { on: bool, scope: Scope },
    /// The oil pump.
    OilPumpSwitch { on: bool, scope: Scope },
    /// The off button of the oil pump.
    OilPumpSwitchOff { on: bool, scope: Scope },
    /// The breaker of the water pump.
    WaterPumpBreakerSwitch { on: bool, scope: Scope },
    /// The water pump.
    WaterPumpSwitch { on: bool, scope: Scope },
    /// The off button of the water pump.
    WaterPumpSwitchOff { on: bool, scope: Scope },
    /// The breaker of the water heater.
    WaterHeaterBreakerSwitch { on: bool, scope: Scope },
    /// The water heater.
    WaterHeaterSwitch { on: bool, scope: Scope },
    /// The two circuits of the cooling water joined.
    WaterCircuitsLinkSwitch { on: bool, scope: Scope },
    /// A switch of the cooling of a diesel-electric locomotive.
    CoolingSwitch { which: CoolingSwitchKind, on: bool },
    /// The emergency excitation of the main generator.
    EmergencyExcitationSwitch { on: bool },
    /// The engine warm by so much, as a scenery sets it \[0 to 1\] (`dizel_HeatSet`).
    DieselHeatSet { value: f32 },
    /// All the levers of a steam locomotive at once.
    SteamControls(Box<rsz_steam::Controls>),

    // ---- the air and the brakes (D) ----
    /// The handle of the train brake to a position.
    BrakeLevelSet { position: f64 },
    /// The handle of the train brake moved by so much.
    BrakeLevelAdd { delta: f64 },
    /// The cap of the handle, of a valve which has one (`SetHandleCapPosition`) \[-1.5 to 2\].
    SetHandleCapPosition { position: f64 },
    /// The independent brake up; 1 a step.
    IncLocalBrakeLevel { speed: f32 },
    /// The independent brake down.
    DecLocalBrakeLevel { speed: f32 },
    /// The independent brake to a position \[0 to 1\] (`SetIndependentPosition`).
    SetIndependentPosition { position: f64 },
    /// The hand brake turned on by so many notches.
    IncManualBrakeLevel { speed: i32 },
    /// The hand brake turned off by so many notches.
    DecManualBrakeLevel { speed: i32 },
    /// The releaser of the brake.
    BrakeReleaser { on: bool },
    /// The setting of the delay: G, P, R, with the magnetic brake or without.
    BrakeDelaySwitch { setting: BrakeDelays },
    /// The setting of the load one up (`IncBrakeMult`).
    IncBrakeMult,
    /// The setting of the load one down (`DecBrakeMult`).
    DecBrakeMult,
    /// The operating mode of the train brake.
    SetBrakeOperatingMode { mode: OperatingModes },
    /// The distributor of this vehicle emptied and cut out, or in again (`b_dmg` of the status of the brake), by the
    /// inspector of the program or by somebody else.
    CutOutBrake { on: bool, by_inspector: bool },
    /// The brake cut out by the inspector claimed back by the driver.
    ClaimBrakeCutOut,
    /// The fuse of the electropneumatic brake.
    EpFuseSwitch { on: bool },
    /// The electropneumatic brake from its button.
    SwitchEpBrake { on: bool },
    /// A universal button of the brake, 0 to 2: what it does is in the definition.
    UniversalBrakeButton { button: u8, on: bool },
    /// The button against the slip.
    AntiSlippingButton,
    /// The chain of the emergency brake in a compartment.
    AlarmChainSwitch { on: bool },
    /// The spring brake on or off.
    SpringBrakeActivate { on: bool },
    /// The spring brake cut out.
    SpringBrakeShutOff { on: bool },
    /// The spring brake released by hand.
    SpringBrakeRelease,
    /// The spring brake switched off whatever holds it, as the driver of the program does (`ReleaseSpringBrake`).
    ReleaseSpringBrake,
    /// The main reservoir filled to a pressure \[bar\], a help of the debug mode (`fillcompressor`).
    FillMainReservoir { pressure: f64 },
    /// The compressor.
    CompressorSwitch { on: bool, scope: Scope },
    /// The switch of the compressor in the vehicle itself.
    CompressorLocalSwitch { on: bool },
    /// The preset of the compressor moved by so many.
    ChangeCompressorPreset { change: i32, scope: Scope },
    /// The pressure the driver takes for that of the whole train \[bar\].
    SetEquivalentPipePressure { pressure: f64 },
    /// The stabiliser of the pressure of the brake pipe begins anew.
    ResetPipeStabiliser,

    // ---- the body (done here) ----
    /// The sand strewn by the driver.
    SandboxManual { on: bool, scope: Scope },
    /// The sand strewn, whoever asks.
    Sandbox { on: bool, scope: Scope },
    /// The vehicle may strew the sand by itself.
    SandboxAutoAllow { on: bool },
    /// The faults of the equipment.
    SetEquipmentFaults { faults: Faults },
    /// The bogies sway on this vehicle.
    SetTruckHunting { on: bool },
    /// Other speed \[m/s\] towards the front of the vehicle.
    SetVelocity { velocity: f64 },
    /// All its damage repaired and the vehicle back on the rails.
    RepairDamage,

    // ---- the couplers (done here) ----
    /// Joins the end with one of another vehicle.
    Attach {
        end: End,
        other: VehicleId,
        other_end: End,
        couplings: Couplings,
        enforce: bool,
        audible: bool,
    },
    /// Takes the coupling of the end apart, if it can be.
    Dettach { end: End },
    /// The coupler may couple by itself on touching.
    AutomaticCoupling { end: End, allowed: bool },
    /// A broken coupler and the one it was joined with repaired.
    RepairCoupler { end: End },
    /// The adapter on the coupler, or off (`attach_adapter`, `remove_adapter`).
    SetAdapter {
        end: End,
        adapter: Option<crate::couplers::state::Adapter>,
    },

    // ---- the doors and the load (E) ----
    /// The doors of a side permitted to open.
    PermitDoors { side: Side, on: bool, scope: Scope },
    /// The preset of the permit moved by so many.
    ChangeDoorPermitPreset { change: i32, scope: Scope },
    /// The step under the doors.
    PermitDoorStep { on: bool, scope: Scope },
    /// The doors only opened from the cab.
    ChangeDoorControlMode { on: bool, scope: Scope },
    /// The doors of a side opened or closed.
    OperateDoors { side: Side, open: bool, scope: Scope },
    /// The doors locked.
    LockDoors { on: bool, scope: Scope },
    /// The signal of departure (`signal_departure`).
    SignalDeparture { on: bool, scope: Scope },
    /// The kind of the load and how much of it.
    AssignLoad { name: String, amount: f32 },
    /// So much of the load comes in.
    LoadStep { amount: f32 },
    /// So much of the load goes out.
    UnloadStep { amount: f32 },
    /// The exchange of the load is over.
    FinishLoadExchange,
    /// The driver was told that it is over.
    AcknowledgeLoadExchange,

    // ---- the cab (E) ----
    /// The cab switched on.
    CabActivisation { enforce: bool },
    /// The cab switched off.
    CabDeactivisation { enforce: bool },
    /// The cab switched on by the crew coming in, where that happens by itself.
    CabActivisationAuto { enforce: bool },
    /// The cab switched off by the crew leaving.
    CabDeactivisationAuto { enforce: bool },
    /// The crew goes towards the front cab (1) or the rear one (-1).
    ChangeCab { direction: i32 },
    /// The crew is in the front cab (1), the rear one (-1) or none (0).
    SetCabOccupied { cab: i32 },
    /// Hauled dead.
    PulleeModeSwitch { on: bool },
    /// The horns blown.
    SetWarningSignal { horns: Horns },
    /// The radio.
    SetRadio { on: bool },
    /// The fuse of the radio.
    SetRadioFuse { on: bool },
    /// The signalling of the braking of the last car.
    SetSignalling { on: bool },
    /// The mirrors stay folded.
    SetMirrorForbidden { on: bool },
    /// The switch of the wipers moved by so many positions; that of one wiper, or the common one.
    StepWiperSelector { wiper: Option<u8>, step: i32 },
    /// The valve of a wiper shut or opened.
    ToggleWiperCutOff { wiper: u8 },
    /// The lever of a wiper held or let go.
    HoldWiperHandle { wiper: u8, held: bool },
    /// The lever of a wiper dragged to a place, 0 parked to 1 at the far end; nothing as it is let go.
    DragWiperHandle { wiper: u8, position: Option<f64> },
    /// The knob of the reducer of a pneumatic wiper, 0 closed to 1 fully open.
    SetWiperReducer { wiper: u8, setting: f64 },
    /// The distance the vehicle has run in its life, from an earlier session.
    SetOdometer(Box<Odometer>),
    /// A cab shows the odometer.
    ShowOdometer,

    // ---- the protection (E) ----
    /// The antenna of the vehicle passed a point along the track.
    AtpRead(Box<Telegram>),
    /// A message of the radio block centre.
    AtpRadio(Box<EtcsMessage>),
    /// The driver enters something at the screen of the ETCS.
    AtpDmi(DriverRequest),
    /// A person drives, and works the screen.
    AtpPersonDriving { person: bool },
    /// The vigilance button pressed down.
    SecurityAcknowledgePress,
    /// The vigilance button let go.
    SecurityAcknowledgeRelease,
    /// The button of the cab signal.
    CabSignalReset,
    /// The vigilance and the cab signal answered at once, as the driver of the program does (`SecuritySystemReset`).
    SecuritySystemReset,
    /// The cab signal of a resonator given by an event of the scenery (`CabSignal`).
    ShpEvent,
    /// The cab signal locked, for the test of the cab.
    SetCabSignalLock { on: bool },
    /// The radio-stop comes, or its brake is released.
    RadiostopSwitch { on: bool },

    // ---- collisions and derailments (E) ----
    /// The vehicle derails by the model of the original.
    Derail { reason: DerailReason },
    /// Hit by a vehicle on another track at a switch: derails to the side (1 the left of its front, -1 the right), pushed
    /// with the acceleration \[m/s2\].
    DerailFlank {
        side: i32,
        acceleration: f64,
        why: String,
    },
    /// Leaves the rails upright at a switch.
    DerailAtSwitch {
        side: i32,
        reason: rsz_dynamics::derailment::Reason,
        why: String,
    },
    /// Leaves the rails running forked: its bogies on two tracks.
    DerailForked { side: i32, why: String },
    /// A vehicle off the track pulls this one off the rails.
    PullOff {
        side: i32,
        acceleration: f64,
        why: String,
    },
    /// A road vehicle wrecked in a road collision.
    WreckOnRoad { why: String },
    /// An end crushed deeper by so many metres.
    CrushEnd { end: End, depth: f64, why: String },
    /// Back on the rails, with its damage.
    Rerail,

    // ---- road vehicles (E) ----
    /// The vehicle goes by the light model of a road vehicle.
    SetRoadSimple { on: bool },
    /// What the driver of a road vehicle asks for, and the way it goes: 1 forward, -1 back.
    SetRoadDemand { demand: Demand, way: i32 },

    // ---- the control cable ----
    /// A command by its name, as an event of a scenery gives it: done in the next step.
    PutCommand {
        text: String,
        value1: f64,
        value2: f64,
        location: DVec3,
    },
    /// The command waiting in the vehicle forgotten.
    ClearPendingCommand,
    /// A command of the control cable sent to the next vehicle out of the rear end (direction 0 or 1) or out of the front one
    /// (-1), as far as the couplings go. The vehicle itself doesn't do it.
    SendCtrlToNext {
        command: WireCommand,
        value: f64,
        direction: f64,
        couplings: Couplings,
    },
    /// A command of the control cable, done at once here and passed on along the couplings (`RunCommand`).
    RunCommand {
        command: WireCommand,
        value1: f64,
        value2: f64,
        couplings: Couplings,
        argument: String,
    },

    // ---- the steam locomotive, at the end for the numbers of the others to stay ----
    /// One lever of a steam locomotive, in its own range (`SteamLever::range`).
    SteamLever { lever: SteamLever, value: f64 },
    /// The fireman tends the fire and the water, or leaves them to the driver.
    SteamFireman { on: bool },
    /// The water, the coal and the sand of a steam locomotive or of its tender \[kg\], no more than there is room for: a stop at a
    /// water crane and a coal stage.
    SteamStores { water: f64, coal: f64, sand: f64 },
}
