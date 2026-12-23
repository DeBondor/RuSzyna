// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/setup.cpp
//! The sounds of the cabs, which stand in `internaldata:` and are the same for all the cabs of a vehicle.

use std::collections::BTreeMap;

use rsz_text::Reader;

use super::gauge::CONTROL_RANGE;
use super::labels::{Control, Lamp};
use crate::sound::{self, Form, Placement, SoundDef};

/// Heard everywhere.
const EVERYWHERE: f32 = -1.0;

const NAME: Form = Form {
    multipart: false,
    range: false,
    amplitude: false,
    frequency: false,
};
const VOLUME: Form = Form {
    amplitude: true,
    ..NAME
};
const VOLUME_AND_PITCH: Form = Form {
    frequency: true,
    ..VOLUME
};

macro_rules! cab_sounds {
    ($( $(#[$meta:meta])* $name:ident $key:literal $form:ident $range:ident; )*) => {
        /// A sound of a cab.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
        pub enum CabSound { $( $(#[$meta])* $name, )* }

        impl CabSound {
            /// Its key.
            pub fn key(self) -> &'static str {
                match self { $( Self::$name => $key, )* }
            }

            /// The sound with that key, how it is written and how far it is heard.
            pub(crate) fn by_key(key: &str) -> Option<(Self, Form, f32)> {
                Some(match key { $( $key => (Self::$name, $form, $range), )* _ => return None })
            }
        }
    };
}

cab_sounds! {
    /// The main controller is moved.
    MainController "ctrl:" NAME CONTROL_RANGE;
    /// The controller of the shunts is moved.
    SecondController "ctrlscnd:" NAME CONTROL_RANGE;
    /// The reverser is moved.
    Reverser "reverserkey:" NAME CONTROL_RANGE;
    /// The buzzer of the vigilance device.
    Buzzer "buzzer:" NAME CONTROL_RANGE;
    /// The buzzer of the automatic train protection.
    CabSignalBuzzer "buzzershp:" NAME CONTROL_RANGE;
    /// ETCS tells something.
    EtcsInfo "etcsinfo:" NAME CONTROL_RANGE;
    /// ETCS tells that the train is too fast.
    EtcsOverspeed "etcsoverspeed:" NAME CONTROL_RANGE;
    /// ETCS warns.
    EtcsWarning "etcswarning:" NAME CONTROL_RANGE;
    /// The screen of ETCS is touched.
    EtcsClick "etcsclick:" NAME CONTROL_RANGE;
    /// The signal of the radio which stops the trains.
    RadioStop "radiostop:" NAME CONTROL_RANGE;
    /// The alarm of a slip.
    SlipAlarm "slipalarm:" NAME CONTROL_RANGE;
    /// The counter of the length of the train has reached it.
    DistanceCounter "distancecounter:" NAME CONTROL_RANGE;
    /// The clockwork of the speedometer.
    Tachometer "tachoclock:" NAME CONTROL_RANGE;
    /// A switch is moved.
    Switch "switch:" NAME CONTROL_RANGE;
    /// A pneumatic switch is moved.
    PneumaticSwitch "pneumaticswitch:" NAME CONTROL_RANGE;
    /// The air at the driver's brake valve.
    BrakeValveAir "airsound:" VOLUME CONTROL_RANGE;
    /// The air into the brake pipe.
    BrakeValveFilling "airsound2:" VOLUME CONTROL_RANGE;
    /// The air of an emergency braking.
    BrakeValveEmergency "airsound3:" VOLUME CONTROL_RANGE;
    /// The air of the control reservoir.
    BrakeValveControl "airsound4:" VOLUME CONTROL_RANGE;
    /// The air of the timing reservoir.
    BrakeValveTiming "airsound5:" VOLUME CONTROL_RANGE;
    /// The air out of the local brake. That of the brake valve if the file has none.
    LocalBrakeAir "localbrakesound:" VOLUME CONTROL_RANGE;
    /// The air into the local brake. That of the brake valve if the file has none.
    LocalBrakeFilling "localbrakesound2:" VOLUME CONTROL_RANGE;
    /// The blocks on the wheels, by the share of the top speed.
    BrakeFriction "brakesound:" VOLUME_AND_PITCH EVERYWHERE;
    /// The main switch opens by itself.
    Fade "fadesound:" NAME CONTROL_RANGE;
    /// The noise of the running wheels; the pitch by the share of the top speed.
    RunningNoise "runningnoise:" VOLUME_AND_PITCH EVERYWHERE;
    /// The body hums at some speed; the pitch by the share of the top speed.
    ResonanceNoise "resonancenoise:" VOLUME_AND_PITCH EVERYWHERE;
    /// The wind; the pitch by the share of the top speed.
    Wind "windsound:" VOLUME_AND_PITCH EVERYWHERE;
    /// The bogies sway; the pitch by the share of the top speed.
    HuntingNoise "huntingnoise:" VOLUME_AND_PITCH EVERYWHERE;
    /// The rain on the roof.
    Rain "rainsound:" NAME EVERYWHERE;
}

/// What a sound of a cab comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundSource {
    /// This control.
    Control(Control),
    /// This lamp.
    Lamp(Lamp),
}

impl CabSound {
    /// What it comes from, if it doesn't give its place: the first of these the cab has, and otherwise the middle of the cab
    /// a metre over its floor.
    pub fn sources(self) -> &'static [SoundSource] {
        use SoundSource as S;
        match self {
            Self::Reverser => &[S::Control(Control::DirKey)],
            Self::MainController => &[S::Control(Control::JointCtrl), S::Control(Control::MainCtrl)],
            Self::SecondController => &[S::Control(Control::ScndCtrl)],
            Self::BrakeValveAir
            | Self::BrakeValveFilling
            | Self::BrakeValveEmergency
            | Self::BrakeValveControl
            | Self::BrakeValveTiming => &[S::Control(Control::BrakeCtrl)],
            Self::LocalBrakeAir | Self::LocalBrakeFilling => {
                &[S::Control(Control::LocalBrake), S::Control(Control::BrakeCtrl)]
            }
            Self::Buzzer | Self::CabSignalBuzzer | Self::DistanceCounter => &[S::Lamp(Lamp::SecurityAware)],
            Self::RadioStop => &[S::Lamp(Lamp::Radio)],
            Self::Tachometer => &[
                S::Control(Control::Tachometer),
                S::Control(Control::TachometerB),
                S::Control(Control::TachometerSteady),
                S::Control(Control::TachometerDigital),
            ],
            _ => &[],
        }
    }
}

/// The sounds of the cabs of a vehicle.
pub type CabSounds = BTreeMap<CabSound, SoundDef>;

/// Reads the sound with that key. Tells whether there is such.
pub(crate) fn read(reader: &mut Reader, key: &str, max_speed: f64, sounds: &mut CabSounds) -> bool {
    let Some((name, form, range)) = CabSound::by_key(key) else {
        return false;
    };
    let is_by_speed = matches!(
        name,
        CabSound::RunningNoise | CabSound::ResonanceNoise | CabSound::Wind | CabSound::HuntingNoise
    );
    let device = SoundDef {
        placement: Some(Placement::Internal),
        range: Some(range),
        chunk_range: if is_by_speed { max_speed as i32 } else { 100 },
        ..SoundDef::default()
    };
    let mut sound = sound::read(reader, form, device);
    if is_by_speed || name == CabSound::BrakeFriction {
        sound.frequency.factor /= (1.0 + max_speed) as f32;
        if !sound.frequency.factor.is_finite() {
            sound.frequency.factor = 0.0;
        }
    }
    sounds.insert(name, sound);
    true
}

/// The sounds a vehicle with `internaldata:` has when the file doesn't give them.
pub(crate) fn add_defaults(sounds: &mut CabSounds) {
    sounds.entry(CabSound::Rain).or_insert_with(|| SoundDef {
        placement: Some(Placement::General),
        range: Some(50.0),
        ..SoundDef::single("rainsound_default")
    });
    for (local, valve) in [
        (CabSound::LocalBrakeAir, CabSound::BrakeValveAir),
        (CabSound::LocalBrakeFilling, CabSound::BrakeValveFilling),
    ] {
        if let Some(sound) = sounds.get(&valve).cloned() {
            sounds.entry(local).or_insert(sound);
        }
    }
}
