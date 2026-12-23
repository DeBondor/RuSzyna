// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/crew.cpp, vehicle/crew.h
//! A driver put into a vehicle or taken off it while the scenery runs: `Crew:<vehicle> <cab> <flags>` of a `putvalues`
//! event. With no name it is for the vehicle which set the event off.

use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

/// What the text of the command begins with, in this very case.
const PREFIX: &str = "Crew:";

/// Whether the text of an event is this command.
pub fn is_command(text: &str) -> bool {
    text.starts_with(PREFIX)
}

/// The cab the command names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// A driver in the front cab.
    Front,
    /// A driver in the rear cab.
    Rear,
    /// No driver.
    Nowhere,
}

/// The command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The name of the vehicle, in lower case. Nothing: the one which set the event off.
    pub vehicle: Option<Name>,
    /// Where the driver goes. Nothing: the scenery gives none of the numbers which mean something.
    pub place: Option<Place>,
    /// The second number, which nothing reads yet.
    pub flags: i32,
}

impl Request {
    /// Reads it from the text and the numbers of an event; nothing if it isn't this command.
    pub fn parse(text: &str, [cab, flags]: [f64; 2]) -> Option<Self> {
        let vehicle = text.strip_prefix(PREFIX)?.to_ascii_lowercase();
        Some(Self {
            vehicle: (!vehicle.is_empty()).then(|| vehicle.into()),
            place: match cab {
                1.0 => Some(Place::Front),
                -1.0 => Some(Place::Rear),
                0.0 => Some(Place::Nowhere),
                _ => None,
            },
            flags: flags.clamp(-65535.0, 65535.0) as i32,
        })
    }
}

/// What the command finds in the vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The vehicle has a cab. A road vehicle and a boat count as having one.
    pub cab: bool,
    /// It has a driver.
    pub driver: bool,
    /// The driver is a computer.
    pub computer: bool,
    /// A player sits in it, whoever drives.
    pub occupied: bool,
    /// Another vehicle of the train has the driver in charge.
    pub driven_from_elsewhere: bool,
}

/// What to do about the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// A computer driver goes into the front cab.
    AddFront,
    /// A computer driver goes into the rear cab.
    AddRear,
    /// The computer driver leaves.
    Remove,
    /// There is no driver to take off.
    Nothing,
    /// The number of the cab means nothing.
    UnknownCab,
    /// A player is in the vehicle, and is never touched.
    Player,
    /// It has a driver already.
    HasDriver,
    /// It has no cab.
    NoCab,
    /// Another vehicle's driver is in charge of the train.
    DrivenFromElsewhere,
}

/// What to do about the command.
pub fn decide(request: &Request, found: Found) -> Decision {
    let Some(place) = request.place else {
        return Decision::UnknownCab;
    };
    if found.occupied || (found.driver && !found.computer) {
        return Decision::Player;
    }
    match place {
        Place::Nowhere if found.driver => Decision::Remove,
        Place::Nowhere => Decision::Nothing,
        _ if found.driver => Decision::HasDriver,
        _ if !found.cab => Decision::NoCab,
        _ if found.driven_from_elsewhere => Decision::DrivenFromElsewhere,
        Place::Front => Decision::AddFront,
        Place::Rear => Decision::AddRear,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(cab: f64) -> Request {
        Request::parse("Crew:EP07-424", [cab, 0.0]).expect("it is the command")
    }

    const EMPTY: Found = Found {
        cab: true,
        driver: false,
        computer: false,
        occupied: false,
        driven_from_elsewhere: false,
    };
    const DRIVEN: Found = Found {
        driver: true,
        computer: true,
        ..EMPTY
    };

    #[test]
    fn the_command_is_told_by_its_prefix_in_this_case_only() {
        assert!(is_command("Crew:EP07-424") && is_command("Crew:"));
        for other in [
            "crew:ep07-424",
            "CREW:EP07-424",
            "Crew",
            "Timetable:Crew:1",
            "SetVelocity",
            "",
        ] {
            assert!(!is_command(other) && Request::parse(other, [1.0, 0.0]).is_none());
        }
    }

    #[test]
    fn the_vehicle_is_named_as_the_scenery_keeps_its_names() {
        assert_eq!(request(1.0).vehicle.as_deref(), Some("ep07-424"));
        assert_eq!(
            [1.0, -1.0, 0.0].map(|cab| request(cab).place),
            [Some(Place::Front), Some(Place::Rear), Some(Place::Nowhere)]
        );
        let of = |text: &str, flags| Request::parse(text, [0.0, flags]).expect("it is the command");
        // only the letters of ASCII are folded, as the reader of the scenery folds them
        assert_eq!(of("Crew:SM42-ŁA", 0.0).vehicle.as_deref(), Some("sm42-Ła"));
        assert_eq!(of("Crew:", 0.0).vehicle, None);
        assert_eq!(of("Crew:a:b", 0.0).vehicle.as_deref(), Some("a:b"));
        assert_eq!(of("Crew:x", 3.0).flags, 3);
        assert_eq!(of("Crew:x", 1e9).flags, 65535);
    }

    #[test]
    fn a_player_is_never_touched_and_a_cab_never_guessed() {
        for cab in [2.0, -2.0, 0.5, -0.5, 1.5, 100.0, f64::NAN] {
            assert_eq!(decide(&request(cab), EMPTY), Decision::UnknownCab);
            assert_eq!(decide(&request(cab), DRIVEN), Decision::UnknownCab);
        }
        assert_eq!(decide(&request(1.0), EMPTY), Decision::AddFront);
        assert_eq!(decide(&request(-1.0), EMPTY), Decision::AddRear);
        assert_eq!(decide(&request(0.0), EMPTY), Decision::Nothing);
        assert_eq!(decide(&request(0.0), DRIVEN), Decision::Remove);
        assert_eq!(decide(&request(1.0), DRIVEN), Decision::HasDriver);
        let player = Found {
            computer: false,
            ..DRIVEN
        };
        let passenger = Found {
            occupied: true,
            ..DRIVEN
        };
        for cab in [1.0, 0.0] {
            assert_eq!(decide(&request(cab), player), Decision::Player);
            assert_eq!(decide(&request(cab), passenger), Decision::Player);
        }
        let wagon = Found { cab: false, ..EMPTY };
        assert_eq!(decide(&request(1.0), wagon), Decision::NoCab);
        let coupled = Found {
            driven_from_elsewhere: true,
            ..EMPTY
        };
        assert_eq!(decide(&request(1.0), coupled), Decision::DrivenFromElsewhere);
    }
}
