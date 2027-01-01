// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h, physics/components/maincircuit.h, physics/components/excitationprotection.h, physics/components/shuntcurrentrelay.h, physics/components/shuntresistancerelay.h
//! The main circuit and the traction motors: what they keep from step to step.

use rsz_core::ByEnd;
use rsz_dynamics::induction_motor::InductionMotor;

use super::circuits::CircuitState;
use crate::types::state_macro::state;

state! {
    /// The line breaker (`LineBreaker`), of a diesel the switch of its engine.
    pub struct LineBreaker {
        /// Closed; of a diesel, the engine runs (`IsClosed`, `Mains`).
        pub closed: bool,
        /// How long the main circuit still initialises \[s\], 0 or less once it is ready (`initCountdown`).
        pub init_countdown: f64,
    }

    /// The line contactors (`LineContactors`).
    pub struct LineContactors {
        /// Closed (`StLinFlag`).
        pub closed: bool,
        /// Held open by the button of the cab (`StLinSwitchOff`).
        pub forced_open: bool,
        /// How long ago they switched \[s\] (`lastSwitchTime`).
        pub since_switch: f64,
    }

    /// The relays which open the main circuit (`ProtectionRelays`).
    pub struct ProtectionRelays {
        /// The undervoltage relay holds: there is voltage enough.
        pub undervoltage_holds: bool = true,
        /// The overvoltage relay holds.
        pub overvoltage_holds: bool = true,
        /// The ground relay holds.
        pub ground_holds: bool = true,
        /// The pressure switch cut the traction off.
        pub pressure_switch: bool,
        /// The pressure switch is tripped by the brake pipe alone (`pipeTripped`).
        pub pipe_tripped: bool,
    }

    /// The main circuit up to the motors.
    pub struct MainCircuit {
        /// The line breaker.
        pub line_breaker: LineBreaker,
        /// The line contactors.
        pub contactors: LineContactors,
        /// The relays.
        pub relays: ProtectionRelays,
    }

    /// What takes the excitation of the generator away (`ExcitationProtection`).
    pub struct ExcitationProtection {
        /// The overspeed relay tripped.
        pub overspeed_tripped: bool,
        /// The vigilance device or the cab signal brakes.
        pub security_braking: bool,
        /// And holds the engine idling (`securityIdling`).
        pub security_idling: bool,
    }

    /// The shunt relays by the speed and the current of a motor, `RelayType=3` (`ShuntCurrentRelay`).
    pub struct ShuntCurrentRelay {
        /// The current is too high to shunt.
        pub blocked: bool,
        /// Which way the change goes which waits: 1 up, -1 down, 0 none.
        pub pending: i32,
        /// How long it has waited \[s\].
        pub timer: f64,
    }

    /// The motors braking the train with their own excitation as the regulator of the ED brake steps it (`TUHEX_*`).
    pub struct Tuhex {
        /// The step it is at (`TUHEX_StageActual`).
        pub stage: i32,
        /// The ED brake works because another vehicle asked for it (`TUHEX_Active`).
        pub active: bool,
        /// The resistors are being changed, the field is taken off (`TUHEX_ResChange`).
        pub resistors_change: bool,
        /// The sum of the currents it holds \[A\] (`TUHEX_Sum`); starts with that of the definition.
        pub sum: f64,
    }

    /// A blower of the traction motors (`cooling_fan`).
    pub struct MotorBlower {
        /// Allowed or asked to work.
        pub enabled: bool,
        /// Asked to stop.
        pub disabled: bool,
        /// Works.
        pub active: bool,
        /// Its revolutions \[1/min\].
        pub revolutions: f32,
        /// How long the reason to stop it has been there \[s\].
        pub stop_timer: f32,
    }

    /// The hand which drives a rail bicycle (`PulseForce`).
    pub struct Pulse {
        /// The force of the push under way \[N\].
        pub force: f64,
        /// How long it still acts \[s\].
        pub timer: f64,
        /// How tired the hand is.
        pub count: i32,
    }

    /// The share of the tractive force each wheelset carries, from the motors of the main circuit
    /// (`wheelsetForceShares`).
    pub struct ForceShares {
        /// The share of each motor.
        pub shares: [f64; 8],
        /// The shares are those of the last step.
        pub given: bool,
        /// What the shares are divided by (`wheelsetForceDivisor`).
        pub divisor: f64 = 1.0,
    }

    /// The traction motors and everything which feeds them.
    pub struct TractionState {
        /// The line breaker, the contactors and the relays.
        pub main: MainCircuit,
        /// The revolutions of the motors, or of the diesel engine \[1/s\] (`enrot`).
        pub revolutions: f64,
        /// The current of a motor \[A\], under 0 for a vehicle driving towards its rear (`Im`).
        pub motor_current: f64,
        /// The current of all the motors, or of the generator \[A\] (`Itot`).
        pub total_current: f64,
        /// Everything the vehicle draws from the line in the step \[A\] (`TotalCurrent`).
        pub line_current: f64,
        /// The voltage given to the motors \[V\] (`EngineVoltage`).
        pub engine_voltage: f64,
        /// The power of the motors \[kW\] (`EnginePower`).
        pub engine_power: f64,
        /// The moment of a motor \[N m\] (`Mm`).
        pub motor_moment: f64,
        /// The moment on a wheelset \[N m\] (`Mw`).
        pub wheel_moment: f64,
        /// The force at the rim of a wheelset \[N\] (`Fw`).
        pub wheel_force: f64,
        /// The tractive force of the vehicle, under 0 towards the rear \[N\] (`Ft`).
        pub force: f64,
        /// The current under which the automatic start steps on \[A\] (`Imin`).
        pub min_current: i32,
        /// The current at which the overload relay trips \[A\] (`Imax`).
        pub max_current: i32,
        /// The overload relay is asked to take the high threshold (`motorOverloadRelayHighThreshold`).
        pub high_overload_threshold: bool,
        /// The overload relay tripped (`FuseFlag`).
        pub fuse_blown: bool,
        /// The relays of the main circuit of a diesel-electric tripped it, and mend it dropping out (`circuitBlewFuse`).
        pub fuse_blown_by_circuit: bool,
        /// The motors run on the resistors (`ResistorsFlag`).
        pub resistors_on: bool,
        /// The revolutions of the fans of the resistors \[1/s\] (`RventRot`).
        pub resistor_fan_revolutions: f64,
        /// The fans of the resistors are switched on by hand (`rventForceOn`).
        pub resistor_fans_forced: bool,
        /// How long the current of a series motor has been over the threshold of the overload relay \[s\] (`Vhyp`). The
        /// original keeps it in a field of the diesels, which starts from 1: a motor overloaded in its very first step trips at
        /// once.
        pub overload_time: f64 = 1.0,
        /// The current of the excitation of the ED brake of series motors \[A\] (`Vadd`), which starts from 1 as well.
        pub brake_excitation: f64 = 1.0,
        /// How much of the energy of the ED brake of induction motors goes to the resistors, 0 to 1 and over (`Vadd`).
        pub resistor_share: f64 = 1.0,
        /// The regulator of the ED brake.
        pub tuhex: Tuhex,
        /// The blowers of the motors, of the front and of the rear bogie (`MotorBlowers`).
        pub blowers: ByEnd<MotorBlower>,
        /// The hand of a rail bicycle.
        pub pulse: Pulse,
        /// The angle of the crank of a simple steam engine \[rad\] (`eAngle`).
        pub crank_angle: f64 = std::f64::consts::PI * 0.5,
        /// The drive of induction motors, of a vehicle which has them.
        pub induction: Option<InductionMotor>,
        /// The number of the supply system the vehicle is set to (`SupplySystems`); 0, none, as before it first had voltage and on
        /// its generator set.
        pub supply_system: i32,
        /// The limit of the current from the line the driver set \[A\]; 0, none (`LineCurrentLimiter`).
        pub line_current_limit: f64,
        /// The traction is cut off over `TractionCutSpeed`, or not back from there yet (`TractionCut`).
        pub cut_by_speed: bool,
        /// The main circuit of a diesel-electric by its own parts, if its definition has them.
        pub circuit: Option<CircuitState>,
        /// The force of each wheelset.
        pub force_shares: ForceShares,
        /// What takes the excitation away.
        pub excitation: ExcitationProtection,
        /// The shunt relays of `RelayType=3`.
        pub shunt_current_relay: ShuntCurrentRelay,
        /// How long the shunt relays of `ShuntResistanceOn` have waited \[s\] (`ShuntResistanceRelay`).
        pub shunt_resistance_timer: f64,
    }
}
