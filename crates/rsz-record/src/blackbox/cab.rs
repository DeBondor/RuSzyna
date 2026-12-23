// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/blackbox.h (cab_sample), vehicle/blackbox.cpp (writer::cab)
//! The sample of the player's train. It grew with the versions of the original: an older one ends sooner.

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use super::flags::{CabDevices, CabFlags, Driver, Engine, Lights, Movement, SecurityFlags};
use super::wire::{Bytes, VehicleNo, Wire, wire};

wire! {
    /// What the computer would do from this place and at this speed.
    ComputerReference {
        /// The speed it would hold \[km/h\].
        target_kmh: f32,
        /// The next change of the limit it sees \[km/h\].
        next_limit_kmh: Option<f32>,
        /// How far that is \[m\].
        next_limit_distance: Option<f32>,
        /// The acceleration it would go for \[m/s2\], below 0 it would brake.
        acceleration: f32,
        /// The way to a stop from this speed \[m\].
        braking_distance: f32,
        /// The highest speed by the timetable \[km/h\].
        timetable_limit_kmh: Option<f32>,
        /// The highest speed of the track \[km/h\].
        track_limit_kmh: Option<f32>,
    }
}

impl Default for ComputerReference {
    /// Nothing is worked out yet.
    fn default() -> Self {
        Self {
            target_kmh: 0.0,
            next_limit_kmh: None,
            next_limit_distance: None,
            acceleration: 0.0,
            braking_distance: 0.0,
            timetable_limit_kmh: None,
            track_limit_kmh: None,
        }
    }
}

/// How much of a [`CabSample`] is known: what came later has its default value in an older recording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CabEdition {
    /// Up to the lights.
    Lights,
    /// And the cab, the train protection and the acceleration across.
    Protection,
    /// And the movement with the lights asked for.
    Movement,
    /// And the lamps there are.
    Lamps,
    /// And the engine, the pressures, the temperatures and the handles.
    Engine,
    /// And the speed of the wheels: all there is.
    #[default]
    Wheels,
}

macro_rules! cab_sample {
    ($($edition:ident { $($(#[$doc:meta])* $field:ident: $kind:ty = $default:expr,)* })*) => {
        /// One look at the player's train, ten in a second.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub struct CabSample {
            /// How much of it is known.
            pub edition: CabEdition,
            $($($(#[$doc])* pub $field: $kind,)*)*
        }

        impl CabSample {
            /// A sample of a vehicle which stands with everything off.
            pub fn new(time: f64, vehicle: VehicleNo) -> Self {
                let mut sample = Self {
                    edition: CabEdition::Wheels,
                    $($($field: $default,)*)*
                };
                sample.time = time;
                sample.vehicle = vehicle;
                sample
            }
        }

        impl Wire for CabSample {
            const LEAST: usize = 121;
            fn put(&self, out: &mut Vec<u8>) {
                $(
                    if self.edition < CabEdition::$edition {
                        return;
                    }
                    $(<$kind as Wire>::put(&self.$field, out);)*
                )*
            }
            fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
                let mut sample = Self::new(0.0, VehicleNo::MIN);
                $(
                    // an edition is written whole or not at all; bytes which don't make one up are of nobody's
                    if CabEdition::$edition > CabEdition::Lights && bytes.left() < 0 $(+ <$kind as Wire>::LEAST)* {
                        return Some(sample);
                    }
                    sample.edition = CabEdition::$edition;
                    $(sample.$field = <$kind as Wire>::take(bytes)?;)*
                )*
                Some(sample)
            }
        }
    };
}

cab_sample! {
    Lights {
        /// Seconds of the simulation since the recording began.
        time: f64 = 0.0,
        /// The vehicle the player is in.
        vehicle: VehicleNo = VehicleNo::MIN,
        /// Where it is.
        position: DVec3 = DVec3::ZERO,
        /// Its speed \[km/h\], positive along its front.
        speed_kmh: f32 = 0.0,
        /// The acceleration along the track \[m/s2\]. The original has the pull of gravity in it when the vehicle stands.
        acceleration: f32 = 0.0,
        /// The odometer \[km\].
        odometer_km: f32 = 0.0,
        /// Who drives.
        driver: Driver = Driver::None,
        /// The state of the cab.
        flags: CabFlags = CabFlags(0),
        /// The position of the master controller.
        main_controller: i8 = 0,
        /// The position of the secondary controller.
        secondary_controller: i8 = 0,
        /// The reverser: -1, 0 or 1.
        reverser: i8 = 0,
        /// The position of the driver's brake valve.
        train_brake: f32 = 0.0,
        /// The local brake, 0 to 1.
        local_brake: f32 = 0.0,
        /// The pressure in the brake cylinder \[bar\].
        brake_cylinder: f32 = 0.0,
        /// The pressure in the brake pipe \[bar\].
        brake_pipe: f32 = 0.0,
        /// The current of the motors \[A\].
        motor_current: f32 = 0.0,
        /// What the computer would do.
        computer: ComputerReference = ComputerReference::default(),
        /// What is switched on.
        devices: CabDevices = CabDevices(0),
        /// The pressure in the main reservoir \[bar\].
        main_reservoir: f32 = 0.0,
        /// The voltage given to the motors \[V\].
        voltage: f32 = 0.0,
        /// The revolutions of the engine or the motors, a minute.
        engine_rpm: f32 = 0.0,
        /// The lights lit at the head of the train.
        lights_head: Lights = Lights(0),
        /// Those lit at its tail.
        lights_tail: Lights = Lights(0),
    }
    Protection {
        /// The cab the player is in: 1 the front one, -1 the rear one, 0 none.
        cab: i8 = 0,
        /// The train protection.
        security: SecurityFlags = SecurityFlags(0),
        /// The acceleration across the track \[m/s2\].
        lateral_acceleration: f32 = 0.0,
    }
    Movement {
        /// What the driver of the train goes by.
        movement: Movement = Movement::Idle,
        /// The lights the timetable or the scenery asks for at the head, nothing for the usual ones.
        light_hint_head: Option<i16> = None,
        /// The same at the tail.
        light_hint_tail: Option<i16> = None,
    }
    Lamps {
        /// The lamps the first vehicle has at its outer end.
        equipped_head: Lights = Lights(0),
        /// Those the last vehicle has.
        equipped_tail: Lights = Lights(0),
    }
    Engine {
        /// What drives the vehicle whose motors the cab drives.
        engine: Engine = Engine::None,
        /// The setting of the brakes: 1 G, 2 P, 4 R, 8 Mg.
        brake_delay: u8 = 0,
        /// The radio channel.
        radio_channel: u8 = 0,
        /// What the driver's brake valve shows on its gauge \[bar\].
        driver_valve: f32 = 0.0,
        /// The pressure in the main reservoir pipe \[bar\].
        feed_pipe: f32 = 0.0,
        /// The oil of the diesel engine \[MPa\].
        oil_pressure: f32 = 0.0,
        /// Its cooling water \[deg C\].
        water_temperature: f32 = 0.0,
        /// Its oil \[deg C\].
        oil_temperature: f32 = 0.0,
        /// The engine itself \[deg C\].
        engine_temperature: f32 = 0.0,
        /// The speed the cruise control is set to \[km/h\].
        speed_control_kmh: f32 = 0.0,
        /// The power of the engine \[kW\].
        engine_power: f32 = 0.0,
        /// The position of the hand brake, 0 released.
        hand_brake: i8 = 0,
        /// The mode of the brakes: 1 PS, 2 PN, 4 EP, 8 MED.
        brake_mode: u8 = 0,
        /// The tones of the horn which sound: 1 low, 2 high, 4 a third.
        horn: u8 = 0,
        /// The one handle of driving and braking of a unit, -1 to 1.
        integrated_controller: f32 = 0.0,
        /// The clutch of a gearbox, 0 open to 1 closed.
        clutch: f32 = 0.0,
        /// The filling of a hydraulic torque converter, 0 to 1.
        converter_fill: f32 = 0.0,
        /// The highest pressure in a brake cylinder of the train \[bar\].
        train_brake_cylinder: f32 = 0.0,
    }
    Wheels {
        /// The speed of the wheels as they turn \[km/h\], as the speedometer shows it.
        wheel_speed_kmh: f32 = 0.0,
    }
}
