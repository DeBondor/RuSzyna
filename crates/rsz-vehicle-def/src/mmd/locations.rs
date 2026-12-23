// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp
//! The section `locations:`: where the doors, the mirrors, the motors and the bogies are, for their sounds.
//!
//! The files count along the vehicle backwards; here all the places are in the space of the vehicle: left, up, forward.

use rsz_text::{Reader, Severity};

use super::walk::{Stray, number, value, word};
use crate::fiz::Body;
use crate::macros::{data, words};
use crate::sound::number_of;

/// More places of a kind than any vehicle has.
const MAX_PLACES: usize = 1000;

words! {
    /// A side of the vehicle, looking to its front.
    pub enum Side {
        /// Left.
        Left,
        /// Right.
        Right,
    }
}

data! {
    /// Where the parts of the vehicle are which sound at their places.
    pub struct Locations {
        /// The doors.
        pub doors: Vec<DoorPlace>,
        /// The loudspeakers over the doors, for the signal of departure.
        pub speakers: Vec<[f32; 3]>,
        /// The mirrors: the left one and the right one of each pair.
        pub mirrors: Vec<MirrorPlace>,
        /// The motors, along the vehicle.
        pub motors: Vec<f32>,
        /// The bogies, along the vehicle.
        pub bogies: Vec<f32>,
    }

    /// A door.
    pub struct DoorPlace {
        /// The side it is on.
        pub side: Side,
        /// Its place [m].
        pub place: [f32; 3],
    }

    /// A mirror.
    pub struct MirrorPlace {
        /// The side it is on.
        pub side: Side,
        /// It is that of the front cab.
        pub is_front: bool,
        /// Its place [m].
        pub place: [f32; 3],
    }
}

/// Reads the section after its keyword. The places of a later section come after those of an earlier one.
pub(super) fn read(reader: &mut Reader, body: &Body, places: &mut Locations) {
    let [width, height] = [body.width as f32, body.height as f32];
    let mut stray = Stray::default();
    loop {
        let Some(token) = word(reader) else {
            reader.report(
                Severity::Warning,
                "expected `endlocations`, but the text ends here",
            );
            break;
        };
        if token == "endlocations" {
            break;
        }
        match token.as_str() {
            "doors:" => each(reader, &token, |reader, along| {
                let sides = value(reader, "the side of the door: left, right or both");
                let on = |side: &str| sides == side || sides == "both";
                if !on("left") && !on("right") {
                    let fault = format!(
                        "expected the side of the door, left, right or both, found `{sides}`; there is no door"
                    );
                    reader.report(Severity::Error, fault);
                }
                if on("left") {
                    places.doors.push(DoorPlace {
                        side: Side::Left,
                        place: [width * 0.5, height * 0.5, along],
                    });
                }
                if on("right") {
                    // the height differs in the original too
                    places.doors.push(DoorPlace {
                        side: Side::Right,
                        place: [width * -0.5, 2.0, along],
                    });
                }
                places.speakers.push([0.0, 3.0, along]);
            }),
            "mirrors:" => each(reader, &token, |_, along| {
                for (side, across) in [(Side::Left, 0.5), (Side::Right, -0.5)] {
                    let place = [width * across, height * 0.5, along];
                    places.mirrors.push(MirrorPlace {
                        side,
                        is_front: along >= 0.0,
                        place,
                    });
                }
            }),
            "tractionmotors:" => each(reader, &token, |_, along| places.motors.push(along)),
            "bogies:" => each(reader, &token, |_, along| places.bogies.push(along)),
            _ => {
                stray.pass(reader, &token, "`locations:`");
                continue;
            }
        }
        stray.end();
    }
}

/// Reads the numbers up to `end`, giving each of them turned to the front.
pub(super) fn each(reader: &mut Reader, what: &str, mut place: impl FnMut(&mut Reader, f32)) {
    let mut count = 0;
    loop {
        let Some(token) = word(reader) else {
            reader.report(
                Severity::Error,
                format!("expected `end` after the places of `{what}`, but the text ends here"),
            );
            return;
        };
        if token == "end" {
            return;
        }
        let along = -number_of(&token, "a place along the vehicle, or `end`", reader);
        count += 1;
        if count == MAX_PLACES {
            reader.report(
                Severity::Error,
                format!("more than {MAX_PLACES} places in `{what}`; the rest is left out"),
            );
        }
        if count < MAX_PLACES {
            place(reader, along as f32);
        }
    }
}

/// The range of the clatter, which comes before the places in `wheel_clatter:`.
pub(super) fn clatter_range(reader: &mut Reader) -> f32 {
    number(reader, "the range of the clatter of the wheels")
}
