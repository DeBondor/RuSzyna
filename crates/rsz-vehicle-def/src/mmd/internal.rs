// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp, vehicle/driverfigure.h, vehicle/DynObj.h
//! The section `internaldata:` outside of the definitions of the cabs: how the vehicle shakes, what its walls muffle, its
//! light, the sign with the destination and the places of the driver.

use rsz_text::{Reader, Severity};

use super::walk::{number, value};
use crate::cab::ByCab;
use crate::macros::data;
use crate::screens::{DestinationSign, Language, script_path};
use crate::sound::amplitude_of;

/// How close the seats of two cabs have to be to be one seat [m].
const SEAT_TOLERANCE: f32 = 0.01;

/// The square roots of the shares of the power walls let through: 0.65, 0.2 and 0.01.
const SOME: f32 = 0.806_225_8;
const STRONG: f32 = 0.447_213_6;
const VERY_STRONG: f32 = 0.1;

data! {
    /// What `internaldata:` says of the vehicle itself.
    pub struct Internal {
        /// The models of the cabs, from the folder of the vehicle; nothing for `none`.
        pub cab_models: ByCab<Option<String>>,
        /// How the camera shakes in the cab.
        pub shaking: Shaking,
        /// What the walls let through.
        pub soundproofing: Soundproofing,
        /// The cabs of both the ends share their place and model.
        pub joint_cabs: bool,
        /// Both the cabs are one desk with one seat.
        pub single_desk: bool,
        /// The colour of the lights in the compartments: red, green, blue.
        pub interior_light: [f32; 3] = [0.9, 0.9 * 216.0 / 255.0, 0.9 * 176.0 / 255.0],
        /// The sign with the destination.
        pub destination_sign: DestinationSign,
        /// Where the figure of the driver stands and sits in the cabs of the ends.
        pub drivers: ByCab<DriverPlace>,
        /// The file of the ladder program of its controller, from the folder of the game. A key of ours: no format of the original names one.
        pub ladder: Option<String>,
    }

    /// The place of a driver.
    pub struct DriverPlace {
        /// Where he stands [m].
        pub standing: Option<[f32; 3]>,
        /// Where he sits [m].
        pub sitting: Option<[f32; 3]>,
    }

    /// How the camera shakes in the cab.
    pub struct Shaking {
        /// The stiffness of the spring the camera is on. A vehicle which doesn't give its own has that of `TDynamicObject::Init`,
        /// not the softer default of `TSpring`.
        pub stiffness: f64 = 125.0,
        /// Its damping.
        pub damping: f64 = 0.002,
        /// How much of the jolts comes through: sideways, up and along.
        pub jolt_scale: [f32; 3] = [0.2, 0.2, 0.1],
        /// The hardest jolt.
        pub jolt_limit: f64 = 2.0,
        /// How much the head turns with the jolts: roll, yaw and pitch.
        pub angle_scale: [f32; 3] = [0.05, 0.0, 0.1],
        /// The shaking of the engine.
        pub engine: EngineShaking,
        /// The swaying of the bogies.
        pub hunting: HuntingShaking,
    }

    /// The shaking of the engine, which comes as it starts and goes as it runs up.
    pub struct EngineShaking {
        /// How hard it is.
        pub scale: f32 = 2.0,
        /// The revolutions it begins at [1/s].
        pub begin: f32 = 1.5,
        /// How fast it grows with them.
        pub begin_factor: f32 = 0.3,
        /// The revolutions it goes from [1/s].
        pub end: f32 = 10.0,
        /// How fast it goes with them.
        pub end_factor: f32 = 0.5,
    }

    /// The swaying of the bogies at speed.
    pub struct HuntingShaking {
        /// How hard it is.
        pub scale: f32 = 1.0,
        /// How often it comes.
        pub frequency: f32 = 1.0,
        /// The speed it begins at [km/h].
        pub begin: f32,
        /// The speed it is full at [km/h].
        pub end: f32,
    }

    /// The factors of the amplitude the walls let through, for a listener in the rear cab, in the engine compartment, in the
    /// front cab, at a window, at a camera which follows the vehicle and at a free one.
    pub struct Soundproofing {
        /// The sounds in the cabs.
        pub internal: [f32; 6] = [1.0, STRONG, 1.0, SOME, STRONG, STRONG],
        /// The sounds of the engine compartment.
        pub engine: [f32; 6] = [STRONG, 1.0, STRONG, SOME, SOME, SOME],
        /// The sounds outside.
        pub external: [f32; 6] = [STRONG, STRONG, STRONG, SOME, SOME, 1.0],
        /// The sounds of the surroundings.
        pub ambient: [f32; 6] = [VERY_STRONG, VERY_STRONG, VERY_STRONG, STRONG, STRONG, 1.0],
        /// The sounds with a soundproofing of their own.
        pub custom: [f32; 6] = [1.0; 6],
    }
}

/// The keys [`Internal::entry`] knows.
pub(super) const KEYS: &[&str] = &[
    "cab0model:",
    "cab1model:",
    "cab2model:",
    "mechspring:",
    "enginespring:",
    "huntingspring:",
    "soundproofing:",
    "jointcabs:",
    "cablight:",
    "pydestinationsign:",
    "luadestinationsign:",
    "wasmdestinationsign:",
    "destinationsignbackground:",
    "driver1pos:",
    "driver1sitpos:",
    "driver2pos:",
    "driver2sitpos:",
    "ladderprogram:",
];

impl DriverPlace {
    /// Where he sits, or stands if there is no seat.
    pub fn seat(&self) -> Option<[f32; 3]> {
        self.sitting.or(self.standing)
    }
}

impl Internal {
    /// Reads the value of a key which isn't a sound. Tells whether it knows the key.
    pub(super) fn entry(&mut self, reader: &mut Reader, token: &str, folder: &str) -> bool {
        match token {
            "cab0model:" => self.cab_models.middle = cab_model(reader),
            "cab1model:" => self.cab_models.front = cab_model(reader),
            "cab2model:" => self.cab_models.rear = cab_model(reader),
            "mechspring:" => {
                let shaking = &mut self.shaking;
                shaking.stiffness = number(reader, "the stiffness of the spring");
                shaking.damping = number(reader, "the damping of the spring");
                shaking.jolt_scale = [(); 3].map(|()| number(reader, "the scale of the jolts"));
                shaking.jolt_limit = number(reader, "the hardest jolt");
                // the file has no yaw
                shaking.angle_scale[0] = number(reader, "the scale of the roll");
                shaking.angle_scale[2] = number(reader, "the scale of the pitch");
            }
            "enginespring:" => {
                self.shaking.engine = EngineShaking {
                    scale: number(reader, "the scale of the shaking"),
                    begin: number::<f32>(reader, "the revolutions it begins at") / 60.0,
                    begin_factor: number(reader, "how fast it grows"),
                    end: number::<f32>(reader, "the revolutions it goes from") / 60.0,
                    end_factor: number(reader, "how fast it goes"),
                };
            }
            "huntingspring:" => {
                self.shaking.hunting = HuntingShaking {
                    scale: number(reader, "the scale of the swaying"),
                    frequency: number(reader, "the frequency of the swaying"),
                    begin: number(reader, "the speed it begins at"),
                    end: number(reader, "the speed it is full at"),
                };
            }
            "soundproofing:" => {
                let Soundproofing {
                    internal,
                    engine,
                    external,
                    ambient,
                    custom,
                } = &mut self.soundproofing;
                for factor in [internal, engine, external, ambient, custom]
                    .into_iter()
                    .flatten()
                {
                    let share = number(reader, "a share of the soundproofing");
                    *factor = amplitude_of(share).unwrap_or(*factor);
                }
            }
            "jointcabs:" => self.joint_cabs = reader.read("jointcabs").unwrap_or_default(),
            "cablight:" => self.interior_light = interior_light(reader),
            "pydestinationsign:" => self.destination_sign.read_python(reader, folder),
            "luadestinationsign:" => self.destination_sign.read_script(reader, Language::Lua, folder),
            "wasmdestinationsign:" => self.destination_sign.read_script(reader, Language::Wasm, folder),
            "destinationsignbackground:" => {
                self.destination_sign.background = Some(value(reader, "the texture of the sign"));
            }
            "driver1pos:" => self.drivers.front.standing = Some(point(reader)),
            "driver1sitpos:" => self.drivers.front.sitting = Some(point(reader)),
            "driver2pos:" => self.drivers.rear.standing = Some(point(reader)),
            "driver2sitpos:" => self.drivers.rear.sitting = Some(point(reader)),
            "ladderprogram:" => {
                let program = value(reader, "the file of the ladder program");
                self.ladder = script_path(folder, &program);
                if self.ladder.is_none() {
                    reader.report(
                        Severity::Error,
                        format!(
                            "the ladder program `{program}` is outside of the folder of the game; left out"
                        ),
                    );
                }
            }
            _ => return false,
        }
        true
    }

    /// Works out what follows from the rest.
    pub(super) fn finish(&mut self) {
        let models = &self.cab_models;
        let seats = (self.drivers.front.seat(), self.drivers.rear.seat());
        self.single_desk = self.joint_cabs
            && models.front.is_some()
            && models.front == models.rear
            && matches!(seats, (Some(front), Some(rear)) if distance(front, rear) <= SEAT_TOLERANCE);
    }
}

fn distance(one: [f32; 3], other: [f32; 3]) -> f32 {
    one.iter()
        .zip(other)
        .map(|(one, other)| (one - other).powi(2))
        .sum::<f32>()
        .sqrt()
}

fn cab_model(reader: &mut Reader) -> Option<String> {
    let name = value(reader, "the model of the cab, or none");
    (name != "none" && !name.is_empty()).then(|| name.replace('\\', "/"))
}

pub(crate) fn point(reader: &mut Reader) -> [f32; 3] {
    [(); 3].map(|()| number(reader, "a place in the cab"))
}

/// Nine numbers: the colours of the dimmed and of the full light of the cab and of a weak one, of which one is used.
fn interior_light(reader: &mut Reader) -> [f32; 3] {
    let colours: [f32; 9] = [(); 9].map(|()| number(reader, "a colour of the light of the cab"));
    let [_, _, _, red, green, blue, ..] = colours;
    [red, green, blue].map(|colour| (colour / 255.0).clamp(0.0, 1.0))
}
