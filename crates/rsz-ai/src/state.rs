// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Driver.h
//! What a driver keeps in mind, in groups. All of it can be cloned, compared and written down.
//!
//! Speeds are in km/h, as the signs give them, and -1 stands for no limit: the comparisons of the original count on it, so
//! it isn't an `Option` here. [`least_speed`] is how two of them are joined.

use std::collections::BTreeMap;

use rsz_core::{ByEnd, End, VehicleId};
use rsz_physics::controllers::field_shunting::Attempt;
use rsz_physics::types::{BySide, DoorClosure, LampSet};
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings};
use serde::{Deserialize, Serialize};

use crate::brake_charge::Charge;
use crate::genset_takeover::Takeover;
use crate::notching::Ammeter;
use crate::orders::OrderList;
use crate::power_stall::Reporter;
use crate::powerless_section::Running;
use crate::signal_scope::{SpeedEnd, SwitchArea};
use crate::uphill_start::Progress;

/// The acceleration from which a driver asks for power \[m/s2\] (`EU07_AI_ACCELERATION`).
pub const ACCELERATION: f64 = 0.05;
/// At or below this he asks for none (`EU07_AI_NOACCELERATION`).
pub const NO_ACCELERATION: f64 = -0.05;
/// What the brake test on the run asks for (`EU07_AI_BRAKINGTESTACCELERATION`).
pub const BRAKE_TEST_ACCELERATION: f64 = -0.06;
/// Slower than this a train stands \[km/h\] (`EU07_AI_NOMOVEMENT`).
pub const NO_MOVEMENT: f64 = 0.05;
/// Faster than this it moves on purpose \[km/h\] (`EU07_AI_MOVEMENT`).
pub const MOVEMENT: f64 = 1.0;
/// The gradient which rolls a standing train back, about 2.5 per mille up \[m/s2\] (`EU07_AI_UPHILLGRAVITY`).
pub const UPHILL_GRAVITY: f64 = -0.025;
/// As far as this a limit goes on past all a driver sees \[m\] (`EU07_AI_SPEEDLIMITEXTENDSBEYONDSCANRANGE`).
pub const BEYOND_SIGHT: f64 = 10_000.0;
/// Up to this speed a start which slipped keeps the sand on \[km/h\] (`EU07_AI_SANDEDSTARTVELOCITY`).
pub const SANDED_START_SPEED: f64 = 15.0;
/// How often a driver looks round \[s\] (`EasyReactionTime`).
pub const REACTION_TIME: f64 = 0.5;
/// And while he prepares the engine (`PrepareTime`).
pub const PREPARE_TIME: f64 = 2.0;
/// How many mistakes calm him down (`maxdriverfails`).
pub const MOST_FAILS: u32 = 4;
/// The rows of the table of the brake, without the one for the speed of now (`BrakeAccTableSize`).
pub const BRAKE_TABLE_ROWS: usize = 20;

/// The lower of two speeds, of which -1 is none (`min_speed`).
pub fn least_speed(one: f64, other: f64) -> f64 {
    if one == -1.0 {
        other
    } else if other == -1.0 {
        one
    } else {
        one.min(other)
    }
}

/// What a driver keeps in mind about the movement of his train (`DrivingFlags`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrivingFlags {
    /// Draw up close to the next stop point; not at the start, nor after turning round.
    pub stop_closer: bool,
    /// Stop at the stop points; off while the locomotive goes round its train.
    pub stop_points: bool,
    /// The vehicle is started, and the driver looks ahead.
    pub active: bool,
    /// Presses the buffers, to uncouple.
    pub press: bool,
    /// Is near another vehicle and may try to couple.
    pub connect: bool,
    /// Leads the train.
    pub primary: bool,
    /// Drives a bank engine, in a train another driver leads (`banks`).
    pub banks: bool,
    /// The train is late.
    pub late: bool,
    /// Doesn't draw up to a signal which doesn't let it go.
    pub stop_here: bool,
    /// Blows the horn on being let go.
    pub start_horn: bool,
    /// Blows it as soon as the brakes are off.
    pub start_horn_now: bool,
    /// Has blown it.
    pub start_horn_done: bool,
    /// All the train has valves of Oerlikon.
    pub oerlikons: bool,
    /// The drive of a multiple unit is on.
    pub power_on: bool,
    /// The way ahead ends for good: the end of the station, or of the track.
    pub track_end: bool,
    /// There is a switch ahead, or under the train.
    pub switch_found: bool,
    /// The conductor is to give the signal to go.
    pub guard_signal: bool,
    /// Drives by sight, past a signal of the automatic block at stop.
    pub by_sight: bool,
    /// The doors were opened: time to close them is to be counted in.
    pub door_opened: bool,
    /// Turns round by going to the other cab: nothing is uncoupled for it.
    pub push_pull: bool,
    /// There is a signal ahead.
    pub signal_found: bool,
    /// There is a stop point ahead.
    pub stop_point_found: bool,
    /// The conductor keeps a door open till the departure.
    pub guard_open_door: bool,
    /// The passengers were warned of the doors closing.
    pub departure_warned: bool,
    /// The scenery asked for the signal Pc6; nothing reads it yet.
    pub signal_pc6: bool,
    /// The scenery asked for the signal A1; nothing reads it yet.
    pub signal_a1: bool,
    /// Told to stand while shunting: he stops and stands until he is told, or let by a signal, to go (`shuntHold`).
    pub shunt_hold: bool,
    /// Told to shunt at the stop point of a stop of his timetable, or to leave vehicles: the stop points don't count until he
    /// drives a train again (`shuntPastStop`).
    pub shunt_past_stop: bool,
}

impl Default for DrivingFlags {
    fn default() -> Self {
        Self {
            stop_closer: false,
            stop_points: true,
            active: false,
            press: false,
            connect: false,
            primary: false,
            late: false,
            stop_here: true,
            start_horn: true,
            start_horn_now: false,
            start_horn_done: false,
            oerlikons: false,
            power_on: false,
            track_end: false,
            switch_found: false,
            guard_signal: false,
            by_sight: false,
            door_opened: false,
            push_pull: false,
            signal_found: false,
            stop_point_found: false,
            guard_open_door: false,
            departure_warned: false,
            signal_pc6: false,
            signal_a1: false,
            shunt_hold: false,
            shunt_past_stop: false,
            banks: false,
        }
    }
}

/// Why a train stands (`TStopReason`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StopReason {
    /// No reason: it should go.
    None,
    /// It wasn't started.
    #[default]
    Asleep,
    /// A signal at stop.
    Signal,
    /// The departure isn't yet.
    Departure,
    /// To turn round.
    TurnRound,
    /// To couple or uncouple.
    Coupling,
    /// Something is in the way.
    Blocked,
    /// It was told to.
    Command,
    /// Told by radio.
    RadioStop,
}

/// What a driver is doing (`TAction`). The original has more of them, and never sets them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    /// Whatever his orders say.
    #[default]
    Awake,
    /// Sleeps, the vehicle shut down.
    Asleep,
}

/// How he drives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Character {
    /// In a hurry (`Psyche`). Nothing makes a driver so: the original doesn't either.
    pub aggressive: bool,
    /// Between two looks round \[s\] (`ReactionTime`).
    pub reaction_time: f64,
    /// His mistakes (`iDriverFailCount`).
    pub fails: u32,
    /// By v2 + 40 v \[km/h\] it gives about the way to stop \[m\] (`fDriverBraking`).
    pub braking: f64,
    /// Kept to an obstacle \[m\] (`fDriverDist`).
    pub distance: f64,
}

/// His orders, and what belongs to them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    /// What the scenery says his job is, for the player (`m_assignment`).
    pub text: String,
    /// The orders.
    pub list: OrderList,
    /// The way he drives, by the ends of his vehicle: 1 to the front, -1 to the rear, 0 not known (`iDirection`).
    pub direction: i8,
    /// The way he is to drive (`iDirectionOrder`).
    pub wanted_direction: i8,
    /// The way to go back to after coupling or uncoupling (`iDirectionBackup`).
    pub direction_before: Option<i8>,
    /// How many vehicles stay with the engine, the rest is to be uncoupled; none: nothing to uncouple (`iVehicleCount`).
    pub keep_vehicles: Option<u32>,
    /// What to couple with, none for driving without coupling (`iCoupler`).
    pub couplings: Couplings,
    /// The end which is being coupled (`iCouplingVehicle`).
    pub coupling_end: Option<(VehicleId, End)>,
    /// The lamps the timetable or the scenery asks for at the head and the tail; none, the usual ones (`m_lighthints`).
    pub lights: ByEnd<Option<LampSet>>,
    /// The speed of shunting (`fShuntVelocity`).
    pub shunt_speed: f64,
}

impl Default for Assignment {
    fn default() -> Self {
        Self {
            text: String::new(),
            list: OrderList::default(),
            direction: 0,
            wanted_direction: 0,
            direction_before: None,
            keep_vehicles: None,
            couplings: Couplings(0),
            coupling_end: None,
            lights: ByEnd::default(),
            shunt_speed: 40.0,
        }
    }
}

/// The end of the limit in force.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LimitEnd {
    /// The speed after it.
    pub velocity: f64,
    /// How far it is \[m\]; not above 0: there is no limit whose end is seen.
    pub distance: f64,
}

/// The speeds he goes by, and the accelerations he wants.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Speeds {
    /// The one he wants now (`VelDesired`).
    pub desired: f64,
    /// The acceleration he wants of the engine and the brakes \[m/s2\] (`AccDesired`).
    pub acceleration: f64,
    /// The part of it taken off for the gradient \[m/s2\] (`fAccDesiredGravity`).
    pub gravity_part: f64,
    /// It averaged over the last looks (`fAccDesiredAv`).
    pub average_acceleration: f64,
    /// The acceleration he likes, less with something in the way (`AccPreferred`).
    pub preferred_acceleration: f64,
    /// 0 while he waits for the train to stop to turn round (`VelforDriver`).
    pub for_driver: f64,
    /// What the signals and the commands let him now (`VelSignal`).
    pub signal: f64,
    /// Of the last signal passed (`VelSignalLast`).
    pub signal_last: f64,
    /// Where the speed of the last signal ends (`signalSpeedEnd`).
    pub signal_speed_end: SpeedEnd,
    /// The switches past it (`signalSwitches`).
    pub signal_switches: SwitchArea,
    /// Of the next signal (`VelSignalNext`).
    pub signal_next: f64,
    /// Of the last limit for a stretch passed (`VelLimitLast`).
    pub limit_last: f64,
    /// Of the line (`VelRoad`).
    pub road: f64,
    /// Past a signal which may be passed at stop (`VelRestricted`).
    pub restricted: f64,
    /// The one to have after [`Speeds::distance`] (`VelNext`).
    pub next: f64,
    /// How far the place is he drives towards \[m\] (`ActualProximityDist`).
    pub distance: f64,
    /// That place is a stop for passengers (`bStopTargetIsPassengerStop`).
    pub next_is_stop: bool,
    /// Where the limit in force ends (`VelLimitLastDist`).
    pub limit_end: LimitEnd,
    /// To the first signal \[m\] (`FirstSemaphorDist`).
    pub first_signal: f64,
    /// The way to go for the train to be past the farthest switch seen \[m\] (`SwitchClearDist`).
    pub switch_clear: f64,
    /// The way to go for it to be past the end of the area of a signal \[m\], -1 with none in sight (`SignalAreaEndDist`).
    pub area_end: f64,
}

impl Default for Speeds {
    fn default() -> Self {
        Self {
            desired: 0.0,
            acceleration: 0.0,
            gravity_part: 0.0,
            average_acceleration: 0.0,
            preferred_acceleration: 0.0,
            for_driver: -1.0,
            signal: 0.0,
            signal_last: -1.0,
            signal_speed_end: SpeedEnd::Unknown,
            signal_switches: SwitchArea::default(),
            signal_next: 0.0,
            limit_last: -1.0,
            road: -1.0,
            restricted: -1.0,
            next: 120.0,
            distance: 1.0,
            next_is_stop: false,
            limit_end: LimitEnd::default(),
            first_signal: 10_000.0,
            switch_clear: 0.0,
            area_end: -1.0,
        }
    }
}

/// How near he draws up, and how exactly he holds a speed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Margins {
    /// Nearer than this he stops at once \[m\] (`fMinProximityDist`).
    pub nearest: f64,
    /// From here on he draws up \[m\] (`fMaxProximityDist`).
    pub farthest: f64,
    /// So much over a limit he doesn't brake \[km/h\] (`fVelPlus`).
    pub over: f64,
    /// So much under it he takes power \[km/h\] (`fVelMinus`).
    pub under: f64,
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            nearest: 30.0,
            farthest: 50.0,
            over: 0.0,
            under: 0.0,
        }
    }
}

/// His clocks \[s\].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timers {
    /// Since he was put into the vehicle (`ElapsedTime`).
    pub elapsed: f64,
    /// Since he last looked round (`LastReactionTime`).
    pub reaction: f64,
    /// Under 0 he waits, from 0 on he may set off by himself (`WaitingTime`).
    pub waiting: f64,
    /// How long he waits so (`WaitingExpireTime`).
    pub patience: f64,
    /// Under 0 the train is to stand (`fStopTime`).
    pub stop: f64,
    /// Under 0 he leaves the controller alone (`fActionTime`).
    pub action: f64,
    /// How long he blows the horn (`fWarningDuration`).
    pub warning: f64,
    /// How long the train has stood (`IdleTime`).
    pub idle: f64,
    /// Under 0 the brake may be moved again (`fBrakeTime`).
    pub brake: f64,
    /// Since the brake was last moved (`fBrakeHeldTime`).
    pub brake_held: f64,
    /// Of the radio switched off and on (`m_radiocontroltime`).
    pub radio: f64,
    /// Since the last line of the physics log (`LastUpdatedTime`).
    pub log: f64,
    /// Until this time of `elapsed` a bus is to stand in a bay (`busStopHoldEnd`).
    pub bus_stop_hold: f64,
}

impl Default for Timers {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            reaction: 0.0,
            waiting: 0.0,
            patience: 31.0,
            stop: 0.0,
            // leaves a person the time to take the place of the computer
            action: -5.0,
            warning: 0.0,
            idle: 0.0,
            brake: 0.0,
            brake_held: 0.0,
            radio: 0.0,
            log: 0.0,
            bus_stop_hold: -1.0,
        }
    }
}

/// The nearest vehicle ahead (`Obstacle`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Obstacle {
    /// Which one, none with the way free.
    pub vehicle: Option<VehicleId>,
    /// The end of it which looks at the train.
    pub end: End,
    /// How far it is \[m\], 10 km without one. In single precision, as the original keeps it.
    pub distance: f64,
}

impl Default for Obstacle {
    fn default() -> Self {
        Self {
            vehicle: None,
            end: End::Front,
            distance: 10_000.0,
        }
    }
}

/// What he knows of his train: as it stands since it was last looked over (`CheckVehicles`), and as it is now
/// (`determine_consist_state`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainFacts {
    /// The vehicle at the head and the one at the tail (`pVehicles`).
    pub ends: ByEnd<VehicleId>,
    /// How many there are (`iVehicles`).
    pub vehicles: u32,
    /// Its length \[m\] (`fLength`).
    pub length: f64,
    /// Its mass \[kg\] (`fMass`).
    pub mass: f64,
    /// The highest speed all of it may go at (`fVelMax`).
    pub max_speed: f64,
    /// The powered vehicles he controls (`ControlledEnginesCount`).
    pub engines: u32,
    /// Hauled, for passengers (`IsPassengerTrain`).
    pub passenger: bool,
    /// For goods (`IsCargoTrain`).
    pub cargo: bool,
    /// And heavy (`IsHeavyCargoTrain`).
    pub heavy_cargo: bool,
    /// The acceleration of it by the gradient under it \[m/s2\] (`fAccGravity`).
    pub gravity: f64,
    /// Its acceleration, that of the gradient if it stands \[m/s2\] (`AbsAccS`).
    pub acceleration: f64,
    /// Its speed by the masses, above 0 the way it goes \[km/h\] (`fConsistVelocity`).
    pub velocity: f64,
    /// The brakes are off as far as it takes to go (`Ready`).
    pub ready: bool,
    /// The pressure in the most applied brake \[bar\] (`fReady`).
    pub brake_pressure: f64,
    /// The brakes are on (`IsConsistBraked`).
    pub braked: bool,
    /// The brakes are off, those which hold the train for a start uphill not counted (`IsConsistReleased`).
    pub released: bool,
    /// The brakes have the air to brake with (`IsConsistCharged`).
    pub charged: bool,
    /// How much light falls on it (`ConsistShade`).
    pub shade: f64,
    /// The doors or steps open on each side, seen the way it goes (`IsAnyDoorOpen`).
    pub doors_open: BySide<bool>,
    /// The doors alone (`IsAnyDoorOnlyOpen`).
    pub leaves_open: BySide<bool>,
    /// The doors permitted to open (`IsAnyDoorPermitActive`).
    pub doors_permitted: BySide<bool>,
    /// Somebody wants out or in and no door is open (`DoesAnyDoorNeedOpening`).
    pub door_needed: bool,
    /// The line breaker of a powered vehicle is open (`IsAnyLineBreakerOpen`).
    pub line_breaker_open: bool,
    /// The overload relay of a converter tripped (`IsAnyConverterOverloadRelayOpen`).
    pub converter_overloaded: bool,
    /// That of motors (`IsAnyMotorOverloadRelayOpen`).
    pub motors_overloaded: bool,
    /// A ground relay tripped (`IsAnyGroundRelayOpen`).
    pub ground_relay_open: bool,
    /// There is a compressor, one is switched on, one is switched on by hand.
    pub compressor: Switched,
    /// The same of the converters.
    pub converter: Switched,
    /// The line contactors of a vehicle wait for its own converter, which its local switch keeps off.
    pub local_converter_off: bool,
    /// A coupler is pulled beyond its strength (`IsAnyCouplerStretched`).
    pub coupler_stretched: bool,
    /// How the doors stand for the lamp which tells they are closed (`DoorClosure`).
    pub door_closure: DoorClosure,
}

/// The devices of one kind in the whole train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switched {
    /// There is one (`IsAny...Present`).
    pub present: bool,
    /// One is switched on, or works by itself (`IsAny...Enabled`).
    pub on: bool,
    /// One is switched on by hand (`IsAny...ExplicitlyEnabled`).
    pub on_by_hand: bool,
}

impl TrainFacts {
    /// Of a single vehicle not looked over yet.
    pub fn of(vehicle: VehicleId) -> Self {
        Self {
            ends: ByEnd::new(vehicle, vehicle),
            vehicles: 0,
            length: 0.0,
            mass: 0.0,
            max_speed: -1.0,
            engines: 0,
            passenger: false,
            cargo: false,
            heavy_cargo: false,
            gravity: 0.0,
            acceleration: 0.0,
            velocity: 0.0,
            ready: false,
            brake_pressure: 0.0,
            braked: false,
            released: true,
            charged: true,
            shade: 1.0,
            doors_open: BySide::default(),
            leaves_open: BySide::default(),
            doors_permitted: BySide::default(),
            door_needed: false,
            line_breaker_open: false,
            converter_overloaded: false,
            motors_overloaded: false,
            ground_relay_open: false,
            compressor: Switched::default(),
            converter: Switched::default(),
            local_converter_off: false,
            coupler_stretched: false,
            door_closure: DoorClosure::None,
        }
    }

    /// Whether a door is open (`doors_open`).
    pub fn is_any_door_open(&self) -> bool {
        self.doors_open.0.contains(&true)
    }

    /// Whether doors are permitted to open (`doors_permit_active`).
    pub fn is_any_door_permitted(&self) -> bool {
        self.doors_permitted.0.contains(&true)
    }
}

/// The deceleration his brake gives, by the speed. The row 0 is for the speed of now, the others for speeds which grow by a
/// twentieth of the highest one (`fBrake_a0`, `fBrake_a1`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakeTable {
    /// With the handle on its first position \[m/s2\].
    pub first: [f64; BRAKE_TABLE_ROWS + 1],
    /// More with each quarter of a position \[m/s2\].
    pub quarter: [f64; BRAKE_TABLE_ROWS + 1],
}

/// The brake test on the run (`RunningBrakeTest`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakeTest {
    /// How far it got.
    pub stage: BrakeTestStage,
    /// Where the braking began, then where its timed part did \[km/h\].
    pub brake_speed: f64,
    /// The speed to release the brakes at \[km/h\].
    pub release_speed: f64,
    /// The speed it ended at \[km/h\].
    pub final_speed: f64,
    /// When the braking began, then how long its timed part took \[s\].
    pub braking_time: f64,
    /// When the release began, then how long it took \[s\].
    pub releasing_time: f64,
    /// The deceleration at the end of the timed part \[m/s2\].
    pub deceleration: f64,
}

/// The stages of a brake test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BrakeTestStage {
    /// For the speed to make it at.
    #[default]
    Waiting,
    /// The brake applied, the electropneumatic one still in.
    Applying,
    /// That one out, the train on air alone.
    SwitchingToAir,
    /// Down by 8 km/h, timed.
    Measuring,
    /// The brakes let go.
    Releasing,
    /// Done.
    Done,
}

impl BrakeTest {
    /// Whether it brakes the train.
    pub fn is_braking(&self) -> bool {
        (BrakeTestStage::Applying..=BrakeTestStage::Measuring).contains(&self.stage)
    }
}

/// By how much the train brakes less than asked for, as he watches it (`BrakingShortfall`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakingShortfall {
    /// At the last look \[m/s2\].
    pub value: f64,
    /// When that was \[s\].
    pub time: f64,
    /// How many looks in a row it has grown.
    pub growth: u32,
}

/// How he brakes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Braking {
    /// The brake of the train (`BrakeSystem`).
    pub system: BrakeSystem,
    /// Brakes by air though there is an electropneumatic brake (`ForcePNBrake`).
    pub force_air: bool,
    /// Where he has the handle, from -2 cut off over 0 running to 6 (`BrakeCtrlPosition`).
    pub handle: f64,
    /// The universal buttons he presses (`UniversalBrakeButtons`).
    pub buttons: u32,
    /// The way to stop \[m\] (`fBrakeDist`).
    pub distance: f64,
    /// What the brake gives by the speed.
    pub table: BrakeTable,
    /// The position he begins with (`BrakingInitialLevel`).
    pub initial_level: f64,
    /// By how much he moves the handle on (`BrakingLevelIncrease`).
    pub level_step: f64,
    /// How late the brake acts \[s by km/h\] (`fBrakeReaction`).
    pub reaction: f64,
    /// The deceleration he begins to brake for \[m/s2\] (`fAccThreshold`).
    pub threshold: f64,
    /// Before the speed is counted in (`fNominalAccThreshold`).
    pub nominal_threshold: f64,
    /// The most deceleration of the blended brakes \[m/s2\] (`fMedAmax`).
    pub blended_deceleration: f64,
    /// The shortfall.
    pub shortfall: BrakingShortfall,
    /// A start uphill.
    pub uphill: Progress,
    /// The brakes of the standing train being charged.
    pub charge: Charge,
    /// The next start waits for them (`bBrakeChargeStart`).
    pub charge_before_start: bool,
    /// The train has moved since it was put down (`bHasRun`).
    pub has_run: bool,
    /// It stands on a light application as well (`bBrakeChargeHold`).
    pub charge_hold: bool,
    /// Under 0 the pipe isn't overcharged again yet \[s\] (`BrakeChargingCooldown`).
    pub filling_pause: f64,
    /// Since when he fills the pipe by the filling position \[s\] (`BrakeChargingStart`).
    pub filling_since: Option<f64>,
    /// Since when the pipes of the vehicles have too much \[s\] (`BrakeChargingPipeOverchargeStart`).
    pub overcharged_since: BTreeMap<VehicleId, f64>,
    /// Since when he can't set off for the brakes \[s\] (`DepartBlockedStart`).
    pub blocked_since: Option<f64>,
    /// A brake is to be cut out at the next stop (`BrakeReinspectionPending`).
    pub reinspect: bool,
    /// The brake test.
    pub test: BrakeTest,
}

impl Default for Braking {
    fn default() -> Self {
        Self {
            system: BrakeSystem::Individual,
            force_air: false,
            handle: 0.0,
            buttons: 0,
            distance: 0.0,
            table: BrakeTable::default(),
            initial_level: 1.0,
            level_step: 0.25,
            reaction: 1.0,
            threshold: 0.0,
            nominal_threshold: 0.0,
            blended_deceleration: 0.8,
            shortfall: BrakingShortfall::default(),
            uphill: Progress::default(),
            charge: Charge::default(),
            charge_before_start: false,
            has_run: false,
            charge_hold: false,
            filling_pause: 0.0,
            filling_since: None,
            overcharged_since: BTreeMap::new(),
            blocked_since: None,
            reinspect: false,
            test: BrakeTest::default(),
        }
    }
}

/// What a command of the scenery says of the wire (`Overhead`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overhead {
    /// Its voltage \[V\], 0 without one (`fOverhead1`).
    pub voltage: f64,
    /// -1 as usual, 0 without current, above 0 with the pantographs down and at this speed at most (`fOverhead2`).
    pub mode: f64,
    /// The track under a vehicle with pantographs is to be driven without current (`iOverheadZero`).
    pub track_without_current: bool,
    /// And with the pantographs down (`iOverheadDown`).
    pub track_without_pantographs: bool,
}

impl Default for Overhead {
    fn default() -> Self {
        Self {
            voltage: 3000.0,
            mode: -1.0,
            track_without_current: false,
            track_without_pantographs: false,
        }
    }
}

/// How he works the engine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Power {
    /// Everything is switched on (`iEngineActive`).
    pub engine_active: bool,
    /// The voltage averaged over his looks \[V\] (`fVoltage`).
    pub voltage: f64,
    /// The wire.
    pub overhead: Overhead,
    /// How a section run without power ahead has him run already (`powerlessAhead`).
    pub powerless_ahead: Running,
    /// The second position didn't take: back to 0 and again (`Need_TryAgain`).
    pub try_again: bool,
    /// A start on which the wheels slipped goes on with sand (`sandedStart.active`).
    pub sanded_start: bool,
    /// When the power was last taken down for a slip \[s\] (`sandedStart.decreaseTime`).
    pub slip_step_time: Option<f64>,
    /// The ammeter of a diesel-electric.
    pub ammeter: Ammeter,
    /// When he last took a position off for the overspeed relay of the excitation \[s\] (`overspeedStepBackTime`).
    pub overspeed_step_time: Option<f64>,
    /// The demand of a diesel unit in per cent (`DizelPercentage`).
    pub diesel_percent: i32,
    /// The same as the speed lets it (`DizelPercentage_Speed`).
    pub diesel_percent_for_speed: i32,
    /// The engine is too cold to be loaded (`IsHeatingTemperatureTooLow`).
    pub too_cold: bool,
    /// What he keeps of the button of the field shunting between his looks (`shuntButton`).
    pub shunt_button: Attempt,
    /// What he knows of the generator set of a dual-mode vehicle (`m_gensettakeover`).
    pub genset: Takeover,
    /// What he told of standing without voltage.
    pub stall: Reporter,
    /// He has told a road vehicle what he asks for (`roadDemandHanded`).
    pub road_demand_given: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_limit_gives_way_to_a_limit() {
        assert_eq!(least_speed(-1.0, 40.0), 40.0);
        assert_eq!(least_speed(40.0, -1.0), 40.0);
        assert_eq!(least_speed(-1.0, -1.0), -1.0);
        assert_eq!(least_speed(0.0, 40.0), 0.0);
        assert_eq!(least_speed(60.0, 40.0), 40.0);
    }

    #[test]
    fn a_brake_test_brakes_from_the_application_to_the_measuring() {
        let braking = |stage| {
            BrakeTest {
                stage,
                ..BrakeTest::default()
            }
            .is_braking()
        };
        use BrakeTestStage::*;
        assert!(![Waiting, Releasing, Done].map(braking).contains(&true));
        assert!(
            ![Applying, SwitchingToAir, Measuring]
                .map(braking)
                .contains(&false)
        );
    }
}
