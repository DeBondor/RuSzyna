// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/scenery_list.cpp, physics/components/couplers.cpp
//! What two vehicles can be coupled with, and why not with more.

use serde::{Deserialize, Serialize};

use super::Car;
use crate::library::{EndFacts, Library, Traction};
use crate::text::{Level, Message, Notice, say};

/// The kinds of connection between two vehicles, as bits of a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coupling {
    /// Its bit.
    pub bit: u32,
}

impl Coupling {
    /// The coupler.
    pub const COUPLER: u32 = 0x1;
    /// The brake pipe.
    pub const BRAKE_PIPE: u32 = 0x2;
    /// The control cable.
    pub const CONTROL: u32 = 0x4;
    /// The high voltage cable.
    pub const HIGH_VOLTAGE: u32 = 0x8;
    /// The gangway.
    pub const GANGWAY: u32 = 0x10;
    /// The pipe of the main reservoir.
    pub const MAIN_PIPE: u32 = 0x20;
    /// The cable of the heating.
    pub const HEATING: u32 = 0x40;
    /// Only a workshop parts it.
    pub const PERMANENT: u32 = 0x80;
    /// The 24 V cable.
    pub const VOLTS_24: u32 = 0x100;
    /// The 110 V cable.
    pub const VOLTS_110: u32 = 0x200;
    /// The 3x400 V cable.
    pub const VOLTS_3X400: u32 = 0x400;
}

/// What is taken for a vehicle nothing is known of: the coupler and the brake pipe.
const USUAL: u32 = Coupling::COUPLER | Coupling::BRAKE_PIPE;

/// Every kind of connection with its name, in the order of the bits.
pub fn couplings() -> Vec<(u32, Message)> {
    vec![
        (Coupling::COUPLER, say!("coupling.coupler")),
        (Coupling::BRAKE_PIPE, say!("coupling.brake_pipe")),
        (Coupling::CONTROL, say!("coupling.control")),
        (Coupling::HIGH_VOLTAGE, say!("coupling.high_voltage")),
        (Coupling::GANGWAY, say!("coupling.gangway")),
        (Coupling::MAIN_PIPE, say!("coupling.main_pipe")),
        (Coupling::HEATING, say!("coupling.heating")),
        (Coupling::PERMANENT, say!("coupling.permanent")),
        (Coupling::VOLTS_24, say!("coupling.volts_24")),
        (Coupling::VOLTS_110, say!("coupling.volts_110")),
        (Coupling::VOLTS_3X400, say!("coupling.volts_3x400")),
    ]
}

/// The names of these connections in one line.
fn names(bits: u32) -> Message {
    let mut found = couplings()
        .into_iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, name)| name);
    let first = found.next().unwrap_or_else(|| say!("coupling.nothing"));
    found.fold(first, |list, name| Message {
        key: "coupling.list".to_owned(),
        pl: format!("{}, {}", list.pl, name.pl),
        en: format!("{}, {}", list.en, name.en),
    })
}

/// Where two vehicles of a train meet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    /// What they are coupled with, as bits.
    pub coupling: u32,
    /// Everything both of them have a connection for.
    pub possible: u32,
    /// What a train is coupled with as a rule.
    pub suggested: u32,
    /// What is wrong with the coupling, or good to know.
    pub notices: Vec<Notice>,
}

/// The joint behind the vehicle at this place. `None` when nothing stands behind it.
pub fn joint(cars: &[Car], place: usize, library: &Library) -> Option<Joint> {
    let (ahead, behind) = (cars.get(place)?, cars.get(place + 1)?);
    let facts = |car: &Car| library.facts(&car.folder, &car.model);
    let (ahead_facts, behind_facts) = (facts(ahead), facts(behind));
    // the end a vehicle has towards the other one
    let ahead_end = ahead_facts.map(|facts| if ahead.turned { &facts.front } else { &facts.rear });
    let behind_end = behind_facts.map(|facts| if behind.turned { &facts.rear } else { &facts.front });
    let of = |end: Option<&EndFacts>| end.map_or(USUAL, |end| end.connections);
    let possible = of(ahead_end) & of(behind_end);

    let mut notices = Vec::new();
    let mut tell = |level, message| notices.push(Notice { level, message });
    let mut suggested = possible;
    if let (Some(one), Some(other)) = (ahead_end, behind_end) {
        let engines =
            [ahead_facts, behind_facts].map(|facts| facts.map(|facts| facts.traction).unwrap_or_default());
        let same_control = !one.control.is_empty() && one.control == other.control;
        // the game itself refuses this one (eu07/maszyna#520)
        let other_engines = !same_control
            && engines.iter().all(|traction| *traction != Traction::None)
            && engines[0] != engines[1]
            && suggested & Coupling::PERMANENT == 0;
        if one.control != other.control || other_engines {
            suggested &= !Coupling::CONTROL;
        }
        if ahead.coupling & Coupling::CONTROL != 0 {
            if other_engines {
                tell(Level::Warning, say!("coupling.other_engines"));
            } else if one.control != other.control {
                let (first, second) = (shown(&one.control), shown(&other.control));
                tell(
                    Level::Warning,
                    say!("coupling.other_control", first = first, second = second),
                );
            }
        }
        if one.coupler != other.coupler && ahead.coupling & Coupling::COUPLER != 0 {
            tell(
                Level::Note,
                say!("coupling.adapter", first = &one.coupler, second = &other.coupler),
            );
        }
    }
    let impossible = ahead.coupling & !possible;
    if impossible != 0 {
        tell(
            Level::Warning,
            say!("coupling.impossible", what = names(impossible)),
        );
    }
    if ahead.coupling == 0 {
        tell(Level::Warning, say!("coupling.none"));
    } else if ahead.coupling & Coupling::COUPLER == 0 {
        tell(Level::Fault, say!("coupling.no_coupler"));
    } else if ahead.coupling & Coupling::BRAKE_PIPE == 0 {
        tell(Level::Warning, say!("coupling.no_brake_pipe"));
    }
    if possible & Coupling::COUPLER == 0 {
        tell(Level::Fault, say!("coupling.cannot"));
    }
    if ahead.gap.abs() > 0.5 && ahead.coupling != 0 {
        // the scenery is read so that a gap uncouples
        tell(Level::Warning, say!("coupling.gap"));
    }
    Some(Joint {
        coupling: ahead.coupling,
        possible,
        suggested,
        notices,
    })
}

fn shown(control: &str) -> Message {
    if control.is_empty() {
        say!("coupling.control_unknown")
    } else {
        Message::plain(control)
    }
}

/// Couples the whole train with everything its vehicles have in common, as somebody who puts a train together would.
/// Couplings which are possible stay if `keep` says so.
pub fn couple(cars: &mut [Car], library: &Library, keep: bool) {
    for place in 0..cars.len() {
        let stays = keep
            && joint(cars, place, library)
                .is_some_and(|joint| joint.coupling != 0 && joint.coupling & !joint.possible == 0);
        if !stays {
            couple_at(cars, place, library);
        }
    }
}

/// Couples one joint anew. Behind the last vehicle there is nothing to couple: only then it carries the signals of the end.
pub(super) fn couple_at(cars: &mut [Car], place: usize, library: &Library) {
    let suggested = joint(cars, place, library).map_or(0, |joint| joint.suggested);
    if let Some(car) = cars.get_mut(place) {
        car.coupling = suggested;
    }
}
