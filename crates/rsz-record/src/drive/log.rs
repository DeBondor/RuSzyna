// SPDX-License-Identifier: MPL-2.0
//! What a drive came to.

use serde::{Deserialize, Serialize};

use super::Trace;
use crate::text::{Language, text};

/// A train not later than this \[s\] is on time: the railways of Poland count it so, below six minutes. The launcher does too.
pub(super) const ON_TIME: f64 = 359.0;
/// The most events which are kept, so that a wrong recording can't fill the memory. All are counted.
pub(super) const MOST_EVENTS: usize = 500;

/// How a stop went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// The train stopped there.
    Stopped,
    /// It stopped, but left before the departure.
    LeftEarly,
    /// It didn't stop.
    Missed,
}

/// A stop of the timetable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// The number of the train.
    pub train: String,
    /// The station.
    pub station: String,
    /// How it went.
    pub outcome: Outcome,
    /// The arrival by the timetable, seconds of the day. The first station has none.
    pub planned_arrival: Option<f64>,
    /// The departure by the timetable.
    pub planned_departure: Option<f64>,
    /// When the train stood, seconds of the day.
    pub arrived: Option<f64>,
    /// When it moved again.
    pub departed: Option<f64>,
    /// How far short of the place to stop at the head stood \[m\], below 0 past it.
    pub short_of_stop: Option<f32>,
}

impl Stop {
    /// How late the train came \[s\], below 0 early. Nothing without an arrival in the timetable.
    pub fn late(&self) -> Option<f64> {
        delay(self.arrived?, self.planned_arrival?)
    }

    /// How late it left \[s\].
    pub fn late_departure(&self) -> Option<f64> {
        delay(self.departed?, self.planned_departure?)
    }

    /// Whether the punctuality counts it: the first station has no arrival, so it counts only if something went wrong there.
    pub fn counts(&self) -> bool {
        self.outcome != Outcome::Stopped || self.late().is_some()
    }

    /// Whether it was made as the timetable wants it.
    pub fn on_time(&self) -> bool {
        self.outcome == Outcome::Stopped && self.late().is_none_or(|late| late <= ON_TIME)
    }
}

/// The time between two times of the day, across midnight the short way.
fn delay(actual: f64, planned: f64) -> Option<f64> {
    let late = (actual - planned + 43_200.0).rem_euclid(86_400.0) - 43_200.0;
    late.is_finite().then_some(late)
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Happening {
    /// A signal was passed at stop.
    SignalPassed {
        /// Its name, or that of its event.
        signal: String,
    },
    /// The train was too fast.
    Speeding {
        /// The most above the limit \[km/h\].
        most_kmh: f32,
        /// How long \[s\].
        seconds: f64,
    },
    /// An emergency braking.
    EmergencyBraking {
        /// The speed then \[km/h\].
        speed_kmh: f32,
    },
    /// The train protection braked, for it wasn't acknowledged in time.
    ProtectionBraking,
    /// A jolt.
    Jolt {
        /// How the acceleration changed \[m/s3\].
        jerk: f32,
    },
    /// A hard braking.
    HardBraking {
        /// The highest deceleration \[m/s2\].
        deceleration: f32,
    },
    /// A coupling with a knock.
    HardCoupling {
        /// The speed of the one against the other \[km/h\].
        speed_kmh: f32,
    },
    /// The train left the rails.
    Derailed {
        /// The speed then \[km/h\].
        speed_kmh: f32,
    },
    /// The horn didn't sound where it was asked for.
    NoHorn,
    /// The train left a station before the departure.
    LeftEarly {
        /// The station.
        station: String,
    },
    /// It didn't stop where it was to.
    MissedStop {
        /// The station.
        station: String,
    },
}

impl Happening {
    /// It in words.
    pub fn text(&self, language: Language) -> String {
        let number = |value: f32, digits| language.number(f64::from(value), digits);
        let say = |key, values: &[(&str, String)]| text(language, key, values);
        match self {
            Self::SignalPassed { signal } => say("event.signal", &[("name", signal.clone())]),
            Self::Speeding { most_kmh, seconds } => {
                let values = [
                    ("speed", number(*most_kmh, 0)),
                    ("seconds", language.number(*seconds, 0)),
                ];
                say("event.speeding", &values)
            }
            Self::EmergencyBraking { speed_kmh } => {
                say("event.emergency", &[("speed", number(*speed_kmh, 0))])
            }
            Self::ProtectionBraking => say("event.vigilance", &[]),
            Self::Jolt { jerk } => say("event.jolt", &[("jerk", number(*jerk, 1))]),
            Self::HardBraking { deceleration } => say(
                "event.hard_braking",
                &[("deceleration", number(*deceleration, 1))],
            ),
            Self::HardCoupling { speed_kmh } => say("event.coupling", &[("speed", number(*speed_kmh, 0))]),
            Self::Derailed { speed_kmh } => say("event.derailed", &[("speed", number(*speed_kmh, 0))]),
            Self::NoHorn => say("event.horn", &[]),
            Self::LeftEarly { station } => say("event.left_early", &[("name", station.clone())]),
            Self::MissedStop { station } => say("event.missed", &[("name", station.clone())]),
        }
    }
}

/// Something which happened, and where.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoggedEvent {
    /// Seconds since the recording began.
    pub time: f64,
    /// The second of the day in the simulation.
    pub second_of_day: f64,
    /// The way since the beginning \[km\].
    pub km: f64,
    /// What.
    pub what: Happening,
}

/// A drive: what the player drove and how. Nothing in it tells who the player is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveLog {
    /// The file of the scenario, without its folder.
    pub scenery: String,
    /// The numbers of the trains, in their order.
    pub trains: Vec<String>,
    /// The name of the vehicle driven the longest way.
    pub vehicle: String,
    /// Its type.
    pub vehicle_kind: String,
    /// The time of the simulation it took \[s\].
    pub duration: f64,
    /// The second of the day it began at.
    pub began: f64,
    /// The end of the recording was reached: nothing was cut off.
    pub complete: bool,
    /// The way the player drove \[km\].
    pub kilometres: f64,
    /// The way the computer drove for the player \[km\].
    pub computer_kilometres: f64,
    /// How long the player drove and the train moved \[s\].
    pub moving_seconds: f64,
    /// The highest speed under the player \[km/h\].
    pub top_speed_kmh: f32,
    /// What the engine of the driven vehicle gave \[kWh\], if it is known.
    pub energy_kwh: Option<f64>,
    /// What it took in braking \[kWh\], of the units which tell it.
    pub braking_kwh: f64,
    /// The stops.
    pub stops: Vec<Stop>,
    /// Signals passed at stop.
    pub signals_passed: u32,
    /// How long the train was more than 5 km/h above the limit \[s\].
    pub speeding_seconds: f64,
    /// Emergency brakings of the player.
    pub emergency_brakings: u32,
    /// Brakings of the train protection for want of an acknowledgement.
    pub protection_brakings: u32,
    /// How many times the train protection had to beep.
    pub protection_reminders: u32,
    /// Jolts.
    pub jolts: u32,
    /// Hard brakings.
    pub hard_brakings: u32,
    /// Couplings with a knock.
    pub hard_couplings: u32,
    /// The train left the rails.
    pub derailed: bool,
    /// Places where the horn was asked for.
    pub horns_asked: u32,
    /// Those where it didn't sound. Told, but not in the score: some sceneries ask in odd places.
    pub horns_missed: u32,
    /// What happened, in its order. No more than 500; `events_left_out` counts the rest.
    pub events: Vec<LoggedEvent>,
    /// The events which aren't in the list.
    pub events_left_out: u32,
    /// The speed along the way.
    pub trace: Trace,
}

impl DriveLog {
    /// The stops which count for the punctuality, and how many of them were made on time.
    pub fn punctuality(&self) -> (usize, usize) {
        let counted = self.stops.iter().filter(|stop| stop.counts());
        let on_time = counted.clone().filter(|stop| stop.on_time()).count();
        (counted.count(), on_time)
    }
}

/// The name of a station as it is shown: without what tells its stop points apart, after a `#`, and with spaces.
pub fn station_name(name: &str) -> String {
    let name = name.split('#').next().unwrap_or_default();
    name.replace('_', " ").trim().to_owned()
}
