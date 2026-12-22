// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h
//! The vehicle as a body on its wheels: speed, acceleration, forces, masses, the sand.

use glam::DVec3;
use rsz_dynamics::adhesion::WheelsetAdhesion;
use rsz_dynamics::weather::BrakeState;

use crate::input::{Catenary, TrackShape, TrackSurface, Weather};
use crate::types::state_macro::state;
use crate::types::{Damage, Faults};

state! {
    /// The masses and the coefficients of the resistance, worked out once a frame (`ComputeConstans`).
    pub struct MassState {
        /// The vehicle with its load and the rotating masses \[kg\] (`TotalMass`).
        pub total: f64,
        /// Its weight \[N\] (`TotalMassxg`).
        pub weight: f64,
        /// The resistance which grows with the square of the speed \[N s2/m2\] (`FrictConst1`).
        pub friction_square: f64,
        /// The rest of the resistance standing \[N\] (`FrictConst2s`).
        pub friction_standing: f64,
        /// The rest of the resistance moving \[N\] (`FrictConst2d`).
        pub friction_moving: f64,
        /// The part of the first one which is the air \[N s2/m2\] (`dragConst`).
        pub drag: f64,
        /// The resistance as an older formula has it, only shown \[N\] (`Ff`).
        pub rolling: f64,
    }

    /// The forces of the last step.
    pub struct ForceState {
        /// Everything which pulls or pushes the vehicle along its axis \[N\] (`FTrain`).
        pub driving: f64,
        /// Everything which holds it back \[N\] (`FStand`).
        pub resisting: f64,
        /// The two together \[N\] (`FTotal`).
        pub total: f64,
        /// The force of the brakes at the wheels \[N\] (`Fb`).
        pub braking: f64,
        /// The force of the cylinders on the shoes with its hysteresis \[kN\] (`Ntotal`).
        pub shoes: f64,
        /// The last coefficient of friction of the shoes, or a force on the way to it, as the original has it (`u`).
        pub shoe_friction: f64,
    }

    /// The wheels.
    pub struct WheelState {
        /// Their revolutions \[1/s\] (`nrot`).
        pub revolutions: f64,
        /// How fast those change \[1/s2\], without a direction (`nrot_eps`).
        pub acceleration: f64,
        /// They slip or slide (`SlippingWheels`).
        pub slipping: bool,
        /// The flats on them \[mm\] (`WheelFlat`).
        pub flat: f64,
        /// Each wheelset by the law of Polach, of a vehicle which has it in its definition.
        pub wheelsets: WheelsetAdhesion,
        /// The bogies may sway (`TruckHunting`).
        pub hunting: bool = true,
    }

    /// The sand.
    pub struct SandState {
        /// How much there is \[kg\]; starts full (`Sand`).
        pub amount: f64,
        /// It is strewn (`SandDose`).
        pub dosing: bool,
        /// The driver strews it (`SandDoseManual`).
        pub manual: bool,
        /// The vehicle strews it by itself (`SandDoseAuto`).
        pub automatic: bool,
        /// The vehicle may strew it by itself (`SandDoseAutoAllow`).
        pub automatic_allowed: bool = true,
    }

    /// The brakes as they were when the physics fell asleep (`sleep_brakes`).
    pub struct SleepingBrakes {
        /// The pressure in the cylinders \[bar\].
        pub cylinder: f64,
        /// The pressure in the cylinder of the spring brake \[bar\].
        pub spring: f64,
        /// The notch of the hand brake.
        pub hand: i32,
        /// The independent brake, 0 to 1.
        pub independent: f64,
    }

    /// The vehicle as a body.
    pub struct BodyState {
        /// The speed along the axis of the vehicle, towards its front \[m/s\] (`V`).
        pub velocity: f64,
        /// The speed without a direction \[km/h\], as at the start of the step (`Vel`).
        pub speed: f64,
        /// The acceleration along the axis \[m/s2\] (`AccS`).
        pub acceleration: f64,
        /// The one across the axis, out of the plane of the track \[m/s2\] (`AccN`).
        pub lateral: f64,
        /// The jolts up and down \[m/s2\] (`AccVert`).
        pub vertical: f64,
        /// The acceleration from the change of the speed, smoothed \[m/s2\] (`AccSVBased`).
        pub smooth_acceleration: f64,
        /// The distance of this step \[m\] (`dL`).
        pub step_distance: f64,
        /// The distance of the steps of the frame so far \[m\] (`MoveLength`).
        pub moved: f64,
        /// The distance since the start, whichever way \[km\] (`DistCounter`).
        pub distance: f64,
        /// The middle of the vehicle in the world \[m\], y up (`Loc`).
        pub location: DVec3,
        /// Moved aside from the middle of the track or of the lane \[m\] (`OffsetTrackH`).
        pub offset_across: f64,
        /// Moved up or down \[m\]: a derailed vehicle, or a ship by its load (`OffsetTrackV`).
        pub offset_up: f64,
        /// The masses.
        pub mass: MassState,
        /// The forces.
        pub forces: ForceState,
        /// The wheels.
        pub wheels: WheelState,
        /// The sand.
        pub sand: SandState,
        /// The physics works; off, the vehicle rests (`PhysicActivation`).
        pub awake: bool = true,
        /// How long since something was switched \[s\], for the rest and the delays (`LastSwitchingTime`).
        pub since_switching: f64,
        /// The brakes as the rest began.
        pub sleeping_brakes: SleepingBrakes,
        /// The damage (`DamageFlag`).
        pub damage: Damage,
        /// The faults of the equipment (`equipmentFaults`).
        pub faults: Faults,
        /// The geometry of the track the vehicle goes by; of a derailed one, where it left it (`RunningShape`).
        pub shape: TrackShape,
        /// The track it goes by (`RunningTrack`).
        pub track: TrackSurface,
        /// The overhead line it goes by (`RunningTraction`).
        pub catenary: Catenary,
        /// The weather it goes in (`RunningWeather`).
        pub weather: Weather,
        /// The water and the ice on the brakes (`BrakeWeather`).
        pub brake_weather: BrakeState,
        /// Both couplers are joined with something (`InsideConsist`).
        pub inside_consist: bool,
        /// The physical model of the couplers covers this vehicle (`CouplerPhysics`).
        pub coupler_physics: bool,
    }
}
