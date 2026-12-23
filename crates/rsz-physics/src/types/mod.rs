// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicletypes.h
//! The enums, the sets of bits and the constants the parts of the vehicle share.
//!
//! What a definition says (the kind of the engine, of the couplers, of the handles) has its types in
//! [`rsz_vehicle_def::fiz`]; the brake valves have theirs in `rsz_brakes`. Here is what the state and the commands use.

pub(crate) mod bits;
pub(crate) mod state_macro;

use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

pub use rsz_core::{ByEnd, End, GRAVITY};

use bits::bits;

pub use state_macro::Device;

/// Friction of steel on steel, of a track which gives none (`Steel2Steel_friction`).
pub const STEEL_FRICTION: f64 = 0.15;
/// How fast the sand is used up \[kg/s\] (`SandSpeed`).
pub const SAND_RATE: f64 = 0.1;
/// 2 pi (`Pirazy2`).
pub const TWO_PI: f64 = 2.0 * std::f64::consts::PI;
/// How many rows the original has for the resistors of the start (`ResArraySize`).
pub const RESISTOR_ROWS: usize = 64;
/// How many rows the original has for the motors past the one of the full field (`MotorParametersArraySize`).
pub const MOTOR_ROWS: usize = 10;
/// The notches of the hand brake (`ManualBrakePosNo`).
pub const HAND_BRAKE_NOTCHES: i32 = 20;
/// The steps of the independent brake (`LocalBrakePosNo`).
pub const INDEPENDENT_BRAKE_STEPS: i32 = 10;
/// Buffers closing in faster than this hurt the vehicles, and don't couple by themselves \[km/h\]
/// (`SafeCollisionVelocity`).
pub const SAFE_COLLISION_SPEED: f64 = 15.0;
/// A delay or a pressure moved by this is out of reach: how the original holds a faulty device (`faultoffset`).
pub const FAULT_OFFSET: f64 = 100_000_001.0;

/// The chances of a failure in a step, for [`crate::fleet::Turn::chance`].
pub mod chance {
    /// Of a problem with the engine (`p_elengproblem`).
    pub const ENGINE_PROBLEM: f64 = 1e-2;
    /// Of a damaged engine (`p_elengdamage`).
    pub const ENGINE_DAMAGE: f64 = 1e-1;
    /// Of a broken coupler (`p_coupldmg`).
    pub const COUPLER_DAMAGE: f64 = 2e-3;
    /// Of a derailment (`p_derail`).
    pub const DERAILMENT: f64 = 1e-3;
    /// Of an accident by the lateral acceleration (`p_accn`).
    pub const LATERAL: f64 = 1e-1;
    /// Of wheels worn by a slip (`p_slippdmg`).
    pub const SLIP_DAMAGE: f64 = 1e-3;
}

bits! {
    /// The damage of a vehicle (`VehicleDamage`, `DamageFlag`).
    pub struct Damage(u16) {
        /// The tyres of the wheels worn thin; of a wagon, the load shifted.
        THIN_WHEEL = 0x1,
        /// Flats on the wheels.
        WHEEL_WEAR = 0x2,
        /// A bearing.
        BEARING = 0x4,
        /// A coupler torn off.
        COUPLING = 0x8,
        /// The fans of the motors; of a wagon, the load damaged.
        FANS = 0x10,
        /// The engine; of a wagon, the load destroyed.
        ENGINE = 0x20,
        /// An axle.
        AXLE = 0x40,
        /// Off the rails.
        DERAILED = 0x80,
        /// The pantographs.
        PANTOGRAPH = 0x100,
    }

    /// The faults of the equipment a scenery or the instructor sets (`EquipmentFault`).
    pub struct Faults(u8) {
        /// The differential relay: opens the line breaker.
        DIFFERENTIAL_RELAY = 0x1,
        /// The control circuits: the line contactors stay open.
        CONTROL = 0x2,
        /// The converter is overloaded.
        CONVERTER = 0x4,
        /// The compressor doesn't start.
        COMPRESSOR = 0x8,
        /// The camshaft stands.
        CAMSHAFT = 0x10,
        /// Emergency braking; does nothing in the original.
        EMERGENCY_BRAKE = 0x20,
    }

    /// The lights lit at an end of the vehicle (`light::`).
    pub struct LampSet(u16) {
        /// The left headlight.
        HEADLIGHT_LEFT = 1,
        /// The left red lamp.
        RED_LEFT = 2,
        /// The upper headlight.
        HEADLIGHT_UPPER = 4,
        /// The right headlight.
        HEADLIGHT_RIGHT = 16,
        /// The right red lamp.
        RED_RIGHT = 32,
        /// The boards of the end of the train.
        END_BOARDS = 64,
        /// The left auxiliary light.
        AUXILIARY_LEFT = 128,
        /// The right auxiliary light.
        AUXILIARY_RIGHT = 256,
        /// The left high beam.
        HIGH_BEAM_LEFT = 512,
        /// The right high beam.
        HIGH_BEAM_RIGHT = 1024,
    }

    /// The horns asked for (`warningSignal`).
    pub struct Horns(u8) {
        /// The low tone.
        LOW = 1,
        /// The high tone.
        HIGH = 2,
        /// The third horn.
        THIRD = 4,
    }

    /// The relays a button of the cab resets (`relay_t`).
    pub struct Relays(u8) {
        /// Ground relay of the main circuit.
        MAIN_GROUND = 1,
        /// Ground relay of the auxiliary circuits.
        AUXILIARY_GROUND = 2,
        /// Overload of the traction motors.
        MOTOR_OVERLOAD = 4,
        /// Overload of the primary side of the converter.
        CONVERTER_PRIMARY = 8,
        /// Overload of the secondary side of the converter.
        CONVERTER_SECONDARY = 16,
        /// Overload of the fans.
        FANS_OVERLOAD = 32,
        /// Overload of the heating.
        HEATING_OVERLOAD = 64,
        /// Overload of the electrodynamic brake.
        DYNAMIC_BRAKE = 128,
    }

    /// What happens as a cab is activated and deactivated (`activation::`, `InactiveCabFlag`).
    pub struct CabActions(u8) {
        /// The emergency brake comes on.
        EMERGENCY_BRAKE = 1,
        /// The mirrors fold.
        MIRRORS = 2,
        /// The pantographs of the cab go up.
        PANTOGRAPHS_UP = 4,
        /// The red lamps are lit.
        RED_LAMPS = 8,
        /// The doors are permitted to open.
        DOOR_PERMIT = 16,
        /// The spring brake comes on.
        SPRING_BRAKE_ON = 32,
        /// The spring brake goes off.
        SPRING_BRAKE_OFF = 64,
        /// The direction goes to neutral.
        NEUTRAL_DIRECTION = 128,
    }

    /// The exchange of the load at a stop (`LoadStatus`).
    pub struct LoadExchange(u8) {
        /// Unloading.
        UNLOADING = 1,
        /// Loading.
        LOADING = 2,
        /// Finished, the driver not told yet.
        FINISHED = 4,
    }
}

/// What the original asks of a set of couplings beside [`Couplings::has`].
pub trait CouplingSet: Copy {
    /// Nothing joined: the vehicles only see each other.
    fn is_none(self) -> bool;
    /// Whether any of the others is in this one (`HasAny`).
    fn any(self, other: Self) -> bool;
    /// This set without the others.
    fn without(self, other: Self) -> Self;
    /// What the two sets have in common.
    fn common(self, other: Self) -> Self;
    /// What only one of them has.
    fn difference(self, other: Self) -> Self;
}

impl CouplingSet for Couplings {
    fn is_none(self) -> bool {
        self.0 == 0
    }

    fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    fn common(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    fn difference(self, other: Self) -> Self {
        Self(self.0 ^ other.0)
    }
}

/// How far a command goes (`range_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    /// Only this vehicle.
    Local,
    /// The vehicles of its unit: those coupled permanently.
    Unit,
    /// All the vehicles which share the control cable.
    #[default]
    Consist,
}

impl Scope {
    /// The couplings a command of this reach needs to go on, nothing for one which stays in the vehicle.
    pub fn couplings(self) -> Option<Couplings> {
        match self {
            Self::Local => None,
            Self::Unit => Some(Couplings::CONTROL.with(Couplings::PERMANENT)),
            Self::Consist => Some(Couplings::CONTROL),
        }
    }
}

/// A side of the vehicle, seen towards its front (`VehicleSide`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    /// The right one, 0 in the original.
    Right,
    /// The left one, 1 in the original.
    Left,
}

impl Side {
    /// Both, in the order of the original.
    pub const BOTH: [Self; 2] = [Self::Right, Self::Left];

    /// 0 for the right one, 1 for the left one.
    pub fn index(self) -> usize {
        match self {
            Self::Right => 0,
            Self::Left => 1,
        }
    }

    /// The opposite one.
    pub fn other(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
        }
    }
}

/// Two things, one of each side of a vehicle; indexed by [`Side`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BySide<T>(pub [T; 2]);

impl<T> std::ops::Index<Side> for BySide<T> {
    type Output = T;
    fn index(&self, side: Side) -> &T {
        &self.0[side.index()]
    }
}

impl<T> std::ops::IndexMut<Side> for BySide<T> {
    fn index_mut(&mut self, side: Side) -> &mut T {
        &mut self.0[side.index()]
    }
}

/// What a switch asks of a valve with separate opening and closing coils (`operation_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Operation {
    /// Neither: the switch let go.
    #[default]
    None,
    /// Opens the valve.
    Enable,
    /// Closes the valve.
    Disable,
    /// The opening coil on.
    EnableOn,
    /// The opening coil off.
    EnableOff,
    /// The closing coil on.
    DisableOn,
    /// The closing coil off.
    DisableOff,
}

impl Operation {
    /// The number the commands along the train carry.
    pub fn number(self) -> i32 {
        self as i32
    }

    /// The operation of a number, if there is one.
    pub fn from_number(number: i32) -> Option<Self> {
        [
            Self::None,
            Self::Enable,
            Self::Disable,
            Self::EnableOn,
            Self::EnableOff,
            Self::DisableOn,
            Self::DisableOff,
        ]
        .into_iter()
        .find(|operation| operation.number() == number)
    }
}

/// Where the traction circuit of a dual-mode vehicle takes its power from (`traction_mode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TractionMode {
    /// From the overhead line.
    #[default]
    Catenary,
    /// From the diesel generator set of the vehicle.
    Genset,
}

/// A switch of the cooling of a diesel-electric locomotive (`CoolingSwitchKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoolingSwitchKind {
    /// The shutters and the fan by the temperatures.
    Automatic,
    /// The shutters of the water.
    WaterShutters,
    /// The shutters of the oil.
    OilShutters,
    /// The fan.
    Fan,
}

/// How the doors of a vehicle stand, for the lamp which tells the driver they are closed (`door_closure_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DoorClosure {
    /// The vehicle has no doors which tell.
    #[default]
    None,
    /// Closed and locked.
    Locked,
    /// Closed, or closing, and not locked.
    Released,
    /// One is open.
    Open,
}

/// What derailed a vehicle in the model of the original (`DerailReason`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DerailReason {
    /// Nothing did.
    #[default]
    None,
    /// The track ended.
    EndOfTrack,
    /// Too fast in a curve.
    TooFast,
    /// The gauge of the track isn't that of the wheels.
    GaugeMismatch,
    /// Not a track for this kind of vehicle.
    WrongTrackType,
    /// A collision.
    Collision,
    /// A switch run through from its frog end.
    TrailedSwitch,
    /// It climbed onto the vehicle it ran into.
    CollisionOverride,
    /// The push of its neighbours lifted its wheels over the rail.
    CollisionPushedOff,
}

/// What woke the physics of a vehicle (`wake_cause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WakeCause {
    /// None of the others.
    Other,
    /// Air from a neighbour along the brake pipe.
    BrakePipe,
    /// Air from a neighbour along the main reservoir pipe.
    MainPipe,
    /// A command.
    Command,
    /// It moves.
    Speed,
    /// It accelerates.
    Acceleration,
    /// A neighbour moves or accelerates.
    Neighbour,
    /// An active cab, something switched lately, or a multiple unit.
    Active,
}

/// 1 for a number which isn't negative, -1 for the others (`Sign`): never 0, on which the forces at a standstill rely.
pub fn sign(value: f64) -> f64 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

/// -1 at the front end, 1 at the rear one (`DirF`): which way a force pulling the coupler of an end pushes the vehicle.
pub fn pull_sign(end: End) -> f64 {
    -end.sign()
}

/// -1 for two vehicles which touch with the same ends, their axes opposed, otherwise 1 (`DirPatch`).
pub fn facing_sign(end: End, other_end: End) -> f64 {
    if end == other_end { -1.0 } else { 1.0 }
}

/// 0 for the front end, 1 for the rear one, as the commands along the train name them (`NumberOf`).
pub fn end_towards(direction: f64) -> End {
    // the end the command leaves by: a direction which isn't negative goes backwards
    if direction >= 0.0 { End::Rear } else { End::Front }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_tell_what_changed() {
        let mut damage = Damage::NONE;
        assert!(damage.insert(Damage::DERAILED));
        assert!(!damage.insert(Damage::DERAILED));
        assert!(damage.has(Damage::DERAILED) && !damage.any(Damage::AXLE));
        assert!(damage.with(Damage::AXLE).has(Damage::AXLE.with(Damage::DERAILED)));
        assert!(damage.remove(Damage::DERAILED) && damage.is_none());
        assert!(!damage.remove(Damage::DERAILED));
    }

    #[test]
    fn a_standstill_counts_as_forward() {
        assert_eq!((sign(0.0), sign(-0.1), sign(-0.0)), (1.0, -1.0, 1.0));
        assert_eq!((pull_sign(End::Front), pull_sign(End::Rear)), (-1.0, 1.0));
        assert_eq!(facing_sign(End::Front, End::Rear), 1.0);
        assert_eq!(facing_sign(End::Rear, End::Rear), -1.0);
        assert_eq!(
            (end_towards(0.0), end_towards(1.0), end_towards(-1.0)),
            (End::Rear, End::Rear, End::Front)
        );
    }

    #[test]
    fn the_numbers_of_the_operations_go_there_and_back() {
        for number in 0..7 {
            assert_eq!(
                Operation::from_number(number).map(Operation::number),
                Some(number)
            );
        }
        assert_eq!(Operation::from_number(7), None);
        assert_eq!(Operation::from_number(-1), None);
    }
}
