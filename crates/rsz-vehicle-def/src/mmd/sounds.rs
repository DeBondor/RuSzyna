// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp
//! The sounds of a vehicle outside of its cabs: the section `sounds:` and those of `internaldata:`.

use std::collections::BTreeMap;

use rsz_text::{Message, Reader, Severity};

use super::locations::{Locations, clatter_range, each};
use super::slots::{At, Section, Slot, SoundSlot, by_key};
use super::walk::{Stray, ends_before, value, word};
use crate::fiz::{EngineKind, FizDef};
use crate::macros::data;
use crate::sound::{self, Form, Formula, Placement, SoundDef, soundproofing};

data! {
    /// The sounds of a vehicle.
    pub struct Sounds {
        /// Those of the devices.
        pub devices: BTreeMap<SoundSlot, DeviceSound>,
        /// The clatter of each of the wheelsets over a joint of the rails, from the front one on.
        pub wheel_clatter: Vec<WheelClatter>,
        /// The announcements to the passengers.
        pub announcements: Announcements,
    }

    /// The sound of a device, which may be there more than once.
    pub struct DeviceSound {
        /// What is heard.
        pub sound: SoundDef,
        /// Where from.
        pub places: Places,
    }

    /// The clatter of a wheelset.
    pub struct WheelClatter {
        /// Its place along the vehicle, forward [m].
        pub along: f32,
        /// What is heard.
        pub sound: SoundDef,
    }

    /// What is said to the passengers. The range is that of the loudspeakers, whatever the sound says.
    pub struct Announcements {
        /// The train gets near a stop.
        pub approaching: Option<SoundDef>,
        /// The train is at a stop.
        pub current: Option<SoundDef>,
        /// The next stop.
        pub next: Option<SoundDef>,
        /// Where the train goes.
        pub destination: Option<SoundDef>,
        /// The chime before the others.
        pub chime: Option<SoundDef>,
        /// The soundproofing of the names of the stops, which come from elsewhere; the sounds here have it already.
        pub soundproofing: Option<[f32; 6]>,
    }
}

/// Where the sound of a device comes from.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Places {
    /// These places in the vehicle [m]: to the left, up, forward. Those of the couplers are the front one and the rear one;
    /// those of the doors, the mirrors and their loudspeakers are in the order of [`Locations`].
    At(Vec<[f32; 3]>),
    /// Each of so many pantographs, whose places the model tells.
    Pantographs(usize),
}

impl Default for Places {
    fn default() -> Self {
        Self::At(Vec::new())
    }
}

impl Sounds {
    /// The sound of the device, if it has one.
    pub fn get(&self, slot: SoundSlot) -> Option<&DeviceSound> {
        self.devices.get(&slot)
    }
}

/// The reader of the sounds, and what it remembers from a section to the next one.
pub(super) struct SoundReader<'f> {
    pub fiz: &'f FizDef,
    pub sounds: Sounds,
    pub locations: Locations,
    /// The pantographs with a sound, which `pantfactors:` makes.
    pub pantographs: usize,
    /// The emitters of the motors, the motors by the frequency, the blowers and the bogies along the vehicle: those of
    /// `locations:`, and the single one a sound makes when there are none.
    pub motors: Vec<f32>,
    pub ac_motors: Vec<f32>,
    pub blowers: Vec<f32>,
    pub bogies: Vec<f32>,
}

impl<'f> SoundReader<'f> {
    pub fn new(fiz: &'f FizDef) -> Self {
        Self {
            fiz,
            sounds: Sounds::default(),
            locations: Locations::default(),
            pantographs: 0,
            motors: Vec::new(),
            ac_motors: Vec::new(),
            blowers: Vec::new(),
            bogies: Vec::new(),
        }
    }

    /// `locations:`
    pub fn read_locations(&mut self, reader: &mut Reader) {
        let [motors, bogies] = [self.locations.motors.len(), self.locations.bogies.len()];
        super::locations::read(reader, &self.fiz.body, &mut self.locations);
        let motors = self.locations.motors.get(motors..).unwrap_or_default();
        for list in [&mut self.motors, &mut self.ac_motors, &mut self.blowers] {
            list.extend_from_slice(motors);
        }
        self.bogies
            .extend_from_slice(self.locations.bogies.get(bogies..).unwrap_or_default());
    }

    /// `sounds:`
    pub fn read_sounds(&mut self, reader: &mut Reader) {
        let mut stray = Stray::default();
        loop {
            let Some(token) = word(reader) else {
                ends_before(reader, "endsounds");
                break;
            };
            if token == "endsounds" {
                break;
            }
            if matches!(token.as_str(), "engine:" | "tractionmotor:" | "tractionacmotor:")
                && self.fiz.body.power <= 0.0
            {
                let english = "`{key}` is left out, for the vehicle has no power";
                reader.tell(
                    Severity::Info,
                    Message::new("vehicle.no-power", english).with("key", &token),
                );
                stray.quiet();
                continue;
            }
            match token.as_str() {
                "wheel_clatter:" => self.wheel_clatter(reader),
                "announcements:" => self.announcements(reader),
                _ if self.device(reader, Section::Sounds, &token) => {}
                _ => {
                    stray.pass(reader, &token, "`sounds:`");
                    continue;
                }
            }
            stray.end();
        }
    }

    /// Reads the sound of the device with that key. Tells whether there is one.
    pub fn device(&mut self, reader: &mut Reader, section: Section, key: &str) -> bool {
        let Some(slot) = by_key(section, key) else {
            return false;
        };
        let place = reader.place();
        let sound = sound::read(reader, slot.form, self.before(slot));
        let sound = self.after(slot, sound);
        let places = self.places(slot, &sound);
        if matches!(&places, Places::At(places) if places.is_empty()) || places == Places::Pantographs(0) {
            let missing = match slot.at {
                At::Pantographs => "`pantfactors:` for a vehicle with pantographs",
                At::Blowers => "`tractionmotors:` in `locations:`, but a `tractionmotor:`",
                At::Mirrors => "`mirrors:` in `locations:`",
                _ => "`doors:` in `locations:`",
            };
            let english = "`{key}` has no place to sound at, for there is no {missing} before it";
            let message = Message::new("vehicle.sound-nowhere", english)
                .with("key", slot.key)
                .with("missing", missing);
            reader.tell_at(&place, Severity::Warning, message);
            return true;
        }
        if self
            .sounds
            .devices
            .insert(slot.slot, DeviceSound { sound, places })
            .is_some()
        {
            let english = "`{key}` is given more than once; the last one counts";
            let message = Message::new("vehicle.given-again", english).with("key", slot.key);
            reader.tell_at(&place, Severity::Info, message);
        }
        true
    }

    /// The sound as it is before it is read.
    fn before(&self, slot: &Slot) -> SoundDef {
        let body = &self.fiz.body;
        let mut sound = SoundDef {
            placement: Some(slot.placement),
            range: Some(slot.range),
            ..SoundDef::default()
        };
        match slot.slot {
            SoundSlot::Loading | SoundSlot::Unloading => {
                // under 0: everywhere in that distance alike
                sound.range = Some(-(body.length * 0.5) as f32);
            }
            SoundSlot::Transmission => {
                sound.amplitude = Formula {
                    factor: 0.029,
                    offset: 0.1,
                };
                sound.frequency = Formula {
                    factor: 0.005,
                    offset: 1.0,
                };
            }
            SoundSlot::BrakeRelease => sound.amplitude.factor = 20.0,
            SoundSlot::RunningNoise => sound.chunk_range = body.max_speed as i32,
            _ => {}
        }
        sound
    }

    /// Takes the units of the file for the volume and the pitch to those of the simulation.
    fn after(&self, slot: &Slot, mut sound: SoundDef) -> SoundDef {
        let fiz = self.fiz;
        let speed = 1.0 + fiz.body.max_speed;
        let power = fiz.engine.max_revolutions * 60.0 + fiz.body.power * 3.0;
        let per = |factor: &mut f32, divisor: f64| *factor = (f64::from(*factor) / divisor) as f32;
        match slot.slot {
            // the sound of these goes by the revolutions alone
            SoundSlot::Engine
                if matches!(
                    fiz.engine.kind,
                    EngineKind::DieselEngine | EngineKind::DieselElectric
                ) => {}
            SoundSlot::Engine | SoundSlot::TractionMotor => sound.amplitude.factor /= power as f32,
            SoundSlot::MotorBlower => {
                let blowers = f64::from(fiz.engine.motor_blowers.speed);
                let divisor = if blowers > 0.0 {
                    blowers * fiz.engine.max_revolutions * 60.0 + fiz.body.power * 3.0
                } else if sound.has_bookends() {
                    // blowers with a speed of their own whose sound has a beginning and an end run at it
                    1.0
                } else {
                    -blowers
                };
                sound.amplitude.factor /= divisor as f32;
                sound.frequency.factor /= divisor as f32;
            }
            SoundSlot::Ventilator => {
                per(&mut sound.amplitude.factor, fiz.series.fan_max_revolutions);
                per(&mut sound.frequency.factor, fiz.series.fan_max_revolutions);
            }
            SoundSlot::BrakeFriction => per(&mut sound.frequency.factor, speed),
            SoundSlot::RunningNoise => {
                per(&mut sound.amplitude.factor, speed);
                per(&mut sound.frequency.factor, speed);
            }
            SoundSlot::WheelSlip => per(&mut sound.amplitude.factor, speed),
            SoundSlot::ClutchSlip => per(&mut sound.frequency.factor, 1.0 + fiz.engine.max_revolutions),
            SoundSlot::BrakeSqueal if sound.amplitude.factor > 10.0 => {
                // an old way to write from which force on it squeals
                sound.amplitude = Formula {
                    factor: 1.0,
                    offset: 0.0,
                };
            }
            _ => {}
        }
        // a vehicle whose revolutions or power aren't given: silent rather than without an end
        for formula in [&mut sound.amplitude, &mut sound.frequency] {
            if !formula.factor.is_finite() {
                formula.factor = 0.0;
            }
        }
        sound
    }

    /// Where the sound comes from. The places along the vehicle go before those of the sound.
    fn places(&mut self, slot: &Slot, sound: &SoundDef) -> Places {
        let body = &self.fiz.body;
        let offset = sound.offset.unwrap_or_default();
        let along = |is_empty: bool, list: &mut Vec<f32>| {
            if is_empty {
                // the only one is where the sound says
                list.push(offset[2]);
                vec![offset]
            } else {
                list.iter().map(|along| [offset[0], offset[1], *along]).collect()
            }
        };
        Places::At(match slot.at {
            At::Origin => vec![offset],
            At::Middle if offset == [0.0; 3] => vec![[0.0, body.height as f32 * 0.5, 0.0]],
            At::Middle => vec![offset],
            At::Couplers => [0.5, -0.5]
                .map(|end| [0.0, 1.0, body.length as f32 * end])
                .to_vec(),
            At::Doors => self.locations.doors.iter().map(|door| door.place).collect(),
            At::Speakers => self.locations.speakers.clone(),
            At::Mirrors => self.locations.mirrors.iter().map(|mirror| mirror.place).collect(),
            At::Motors => along(self.motors.is_empty(), &mut self.motors),
            At::AcMotors => along(self.ac_motors.is_empty(), &mut self.ac_motors),
            // it asks for the motors, not for the blowers
            At::Blowers => along(self.motors.is_empty(), &mut self.blowers),
            At::Bogies => along(self.bogies.is_empty(), &mut self.bogies),
            At::Pantographs => return Places::Pantographs(self.pantographs),
        })
    }

    fn wheel_clatter(&mut self, reader: &mut Reader) {
        let range = clatter_range(reader);
        let clatter = &mut self.sounds.wheel_clatter;
        each(reader, "wheel_clatter:", |reader, along| {
            let device = SoundDef {
                placement: Some(Placement::External),
                range: Some(range),
                offset: Some([0.0, 0.0, along]),
                ..SoundDef::default()
            };
            let mut sound = sound::read(reader, Form::default(), device);
            sound.offset = Some([0.0, 0.0, along]);
            clatter.push(WheelClatter { along, sound });
        });
        clatter.sort_by(|left, right| right.along.total_cmp(&left.along));
    }

    fn announcements(&mut self, reader: &mut Reader) {
        let announcements = &mut self.sounds.announcements;
        while let Some(key) = word(reader).filter(|key| key != "}") {
            if !key.ends_with(':') {
                continue;
            }
            let target = match key.as_str() {
                "soundproofing:" => {
                    announcements.soundproofing = Some(soundproofing(reader));
                    continue;
                }
                "near_stop:" => &mut announcements.approaching,
                "stop:" => &mut announcements.current,
                "next_stop:" => &mut announcements.next,
                "destination:" => &mut announcements.destination,
                "chime:" => &mut announcements.chime,
                _ => {
                    reader.report(
                        Severity::Warning,
                        format!("`{key}` is unknown in `announcements:`"),
                    );
                    value(reader, "its value");
                    continue;
                }
            };
            let device = SoundDef {
                placement: Some(Placement::Engine),
                range: Some(50.0),
                ..SoundDef::default()
            };
            *target = Some(sound::read(reader, Form::default(), device));
        }
        let Announcements {
            approaching,
            current,
            next,
            destination,
            chime,
            soundproofing,
        } = announcements;
        for sound in [approaching, current, next, destination, chime]
            .into_iter()
            .flatten()
        {
            sound.soundproofing = sound.soundproofing.or(*soundproofing);
        }
    }

    /// Gives a rail vehicle the sounds every one has when the file has none.
    pub fn add_defaults(&mut self) {
        if self.fiz.body.category.flag() & 1 == 0 {
            return;
        }
        let powered = self.fiz.body.power > 0.0;
        for (needed, slot, name) in [
            (powered, SoundSlot::MotorWithoutResistors, "wejscie_na_bezoporow"),
            // its name is written so in the original
            (powered, SoundSlot::MotorParallel, "wescie_na_drugi_uklad"),
            (true, SoundSlot::BrakeRelease, "[1007]estluz"),
            (true, SoundSlot::CouplerAttach, "couplerattach_default"),
            (true, SoundSlot::CouplerDetach, "couplerdetach_default"),
            (true, SoundSlot::CouplerStretch, "couplerstretch_default"),
            (true, SoundSlot::BufferClash, "bufferclamp_default"),
            (true, SoundSlot::WheelFlat, "lomotpodkucia"),
            (true, SoundSlot::Curve, "curve"),
        ] {
            if !needed
                || self
                    .sounds
                    .get(slot)
                    .is_some_and(|device| !device.sound.is_empty())
            {
                continue;
            }
            let device = slot.slot();
            let mut sound = SoundDef {
                main: SoundDef::single(name).main,
                ..self.before(device)
            };
            match slot {
                SoundSlot::WheelFlat => {
                    sound.frequency = Formula {
                        factor: 0.23,
                        offset: 0.0,
                    }
                }
                // the volume of `unbrake:` is set only as its key is read
                SoundSlot::BrakeRelease => sound.amplitude = Formula::default(),
                _ => {}
            }
            let places = self.places(device, &sound);
            self.sounds.devices.insert(slot, DeviceSound { sound, places });
        }
    }
}
