// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp
//! The `.mmd` files: how a vehicle looks, moves and sounds, and its cabs.
//!
//! A file has the sections `models:`, `locations:`, `sounds:` and `internaldata:`, the last of which goes to the end of the
//! file with the definitions of the cabs in it. What some of the figures mean depends on the vehicle, so they are read with
//! its `.fiz` at hand.

mod doors;
pub(crate) mod internal;
mod locations;
mod models;
mod slots;
mod sounds;
#[cfg(test)]
mod tests;
pub(crate) mod walk;

use std::io;

use rsz_text::{Diagnostics, Files, RandomSource, Reader, Severity};

pub use doors::DoorWing;
pub use internal::{DriverPlace, EngineShaking, HuntingShaking, Internal, Shaking, Soundproofing};
pub use locations::{DoorPlace, Locations, MirrorPlace, Side};
pub use models::{
    Animations, CouplerAdapter, Models, PantographFactors, Pantographs, SlottedLever, WheelKind, Wiper,
};
pub use slots::SoundSlot;
pub use sounds::{Announcements, DeviceSound, Places, Sounds, WheelClatter};

use crate::cab::{self, CabPlace, CabSound, CabSounds, Cabs};
use crate::fiz::FizDef;
use crate::macros::data;
use slots::{Section, by_key};
use sounds::SoundReader;
use walk::{Stray, word};

data! {
    /// A vehicle as its `.mmd` shows it.
    pub struct Mmd {
        /// The folder of the vehicle, which the names of the models and of the sounds are from. It is empty or ends with `/`.
        pub folder: String,
        /// The models.
        pub models: Models,
        /// Where the doors, the mirrors, the motors and the bogies are.
        pub locations: Locations,
        /// The sounds outside of the cabs.
        pub sounds: Sounds,
        /// What `internaldata:` says of the vehicle itself.
        pub internal: Internal,
        /// The cabs.
        pub cabs: Cabs,
        /// The sounds of the cabs.
        pub cab_sounds: CabSounds,
    }
}

/// Which vehicle a file is read for. A file may ask for the names with `(p1)`, `(p2)` and `(p3)`.
pub struct Vehicle<'v> {
    /// Its name in the scenery.
    pub name: &'v str,
    /// Its type, which is the name of the `.mmd` without the ending.
    pub type_name: &'v str,
    /// Its skin; `none` for none.
    pub skin: &'v str,
    /// Its `.fiz`.
    pub fiz: &'v FizDef,
}

/// Reads the `.mmd` of the vehicle in the folder, which is empty or ends with `/`. The faults of the text go to the
/// diagnostics; only a file which can't be opened is an error. `random` draws one of the files of `include [ ... ] end`; without
/// it the first one is taken.
pub fn read_mmd(
    files: &dyn Files,
    folder: &str,
    vehicle: &Vehicle,
    mut random: Option<&mut dyn RandomSource>,
    diagnostics: &Diagnostics,
) -> io::Result<Mmd> {
    let name = format!("{}.mmd", vehicle.type_name);
    let fiz = vehicle.fiz;
    files.open(&format!("{folder}{name}"))?;

    // the original reads it as an include, to give it the names of the vehicle
    let names = [vehicle.name, vehicle.type_name, vehicle.skin]
        .map(quoted)
        .join(" ");
    let include = format!("include {} {names} end", quoted(&name));
    let reader = Reader::from_text(files, folder, &name, &include, diagnostics).with_random_includes();
    let reader = match &mut random {
        Some(random) => reader.with_random(*random),
        None => reader,
    };
    let mut mmd = read_vehicle(reader, folder, fiz);

    // and each of the cabs anew, by itself and without the names
    for place in CabPlace::ALL {
        let reader = Reader::open(files, folder, &name, diagnostics)?.with_random_includes();
        let reader = match &mut random {
            Some(random) => reader.with_random(*random),
            None => reader,
        };
        *mmd.cabs.slot(place) = cab::read(reader, place, folder, fiz);
    }
    Ok(mmd)
}

/// A name as one word of a file.
fn quoted(name: &str) -> String {
    let name: String = name.chars().filter(|letter| *letter != '"').collect();
    if name.is_empty() {
        "none".to_owned()
    } else {
        format!("\"{name}\"")
    }
}

/// Everything but the cabs.
fn read_vehicle(mut reader: Reader, folder: &str, fiz: &FizDef) -> Mmd {
    let mut mmd = Mmd {
        folder: folder.to_owned(),
        ..Mmd::default()
    };
    let mut sounds = SoundReader::new(fiz);
    let mut stray = Stray::default();
    let mut has_models = false;
    let reader = &mut reader;
    while let Some(token) = word(reader) {
        match token.as_str() {
            "models:" => {
                has_models = true;
                sounds.pantographs = models::read(reader, fiz, &mut mmd.models);
            }
            "sounds:" => sounds.read_sounds(reader),
            "locations:" => sounds.read_locations(reader),
            "internaldata:" => read_internal(reader, folder, &mut mmd, &mut sounds),
            _ => {
                stray.pass(reader, &token, "a .mmd outside of its sections");
                continue;
            }
        }
        stray.end();
    }
    if !has_models {
        reader.report(Severity::Error, "the file has no `models:`");
    } else if mmd.models.animations == Animations::default() {
        reader.report(
            Severity::Warning,
            "nothing moves, for `animations:` is missing or empty",
        );
    }
    mmd.internal.finish();
    sounds.add_defaults();
    mmd.sounds = sounds.sounds;
    mmd.locations = sounds.locations;
    mmd
}

/// `internaldata:`, which takes the rest of the file.
fn read_internal(reader: &mut Reader, folder: &str, mmd: &mut Mmd, sounds: &mut SoundReader) {
    let mut stray = Stray::default();
    let mut is_in_cab = false;
    while let Some(token) = word(reader) {
        let is_known = mmd.internal.entry(reader, &token, folder)
            || sounds.device(reader, Section::Internal, &token)
            || cab::sounds::read(reader, &token, sounds.fiz.body.max_speed, &mut mmd.cab_sounds);
        if is_known {
            stray.end();
        } else if CabPlace::from_definition(&token).is_some() {
            // what is in the cabs is told about where they are read
            is_in_cab = true;
        } else if !is_in_cab {
            stray.pass(reader, &token, "`internaldata:`");
        }
    }
    cab::sounds::add_defaults(&mut mmd.cab_sounds);
}

/// The key is one `internaldata:` has for the whole vehicle, though it may stand after a cab.
pub(crate) fn is_of_the_vehicle(key: &str) -> bool {
    internal::KEYS.contains(&key)
        || by_key(Section::Internal, key).is_some()
        || CabSound::by_key(key).is_some()
}
