// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (CHECKS, LOG_CHECKS, BLACKBOX_CHECKS)
//! The checks of a case: each looks at one thing the run left behind.

mod log;
mod map;
mod recorded;
mod rows;

use regex::Regex;
use serde::{Deserialize, Deserializer};

use crate::blackbox::{Driver, Recording};
use crate::tape::TapeRow;

/// What a run left behind.
#[derive(Clone, Copy, Debug, Default)]
pub struct Evidence<'a> {
    /// The log of the vehicle under test, see [`parse_tape`](crate::tape::parse_tape).
    pub rows: &'a [TapeRow],
    /// The log of the program.
    pub log: &'a str,
    /// The black box.
    pub black_box: Option<&'a Recording>,
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The name of the check, or `end` for how the run ended, or `errors` for its log of errors.
    pub check: &'static str,
    /// It is as the case wants it.
    pub passed: bool,
    /// What was found.
    pub detail: String,
}

/// Whether it is as wanted, and what was found.
type Found = (bool, String);

/// A regular expression of a case.
#[derive(Clone, Debug)]
pub struct Pattern(pub Regex);

impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Regex::new(&text).map(Self).map_err(serde::de::Error::custom)
    }
}

/// A driver as a case names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WantedDriver {
    /// Nobody.
    None,
    /// A person.
    User,
    /// The computer.
    Ai,
}

impl WantedDriver {
    fn driver(self) -> Driver {
        match self {
            Self::None => Driver::None,
            Self::User => Driver::Human,
            Self::Ai => Driver::Computer,
        }
    }
}

/// Which end of a vehicle leads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The front.
    #[default]
    Front,
    /// The rear.
    Rear,
}

macro_rules! defaults {
    ($($name:ident: $kind:ty = $value:expr;)*) => {
        $(fn $name() -> $kind { $value })*
    };
}
defaults! {
    first: usize = 1;
    five: f64 = 5.0;
    twenty: f64 = 20.0;
    fast: f64 = 20.0;
    creeping: f64 = 2.0;
    still: f64 = 0.5;
    metre: f64 = 1.0;
    minute: f64 = 60.0;
    off_line: f64 = 0.75;
    detour: f64 = 5.0;
}

/// A check, by the `type` of the case file. Speeds are in km/h, times in s, ways in m, pressures in bar.
///
/// The first group looks at the log of the vehicle, the second (`log_contains` to `bufferstop`) at the log of the program, the
/// third at the black box. Where a check names a vehicle, `{{vehicle}}` stands for the one under test.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[allow(missing_docs)]
pub enum Check {
    /// It reaches a speed within a time, but not before `after`.
    Starts {
        min_speed: f64,
        within: f64,
        after: Option<f64>,
    },
    /// It never goes faster.
    MaxSpeed {
        limit: f64,
        #[serde(default)]
        tolerance: f64,
        from_distance: Option<f64>,
        until_distance: Option<f64>,
    },
    /// The light of the security system comes on first between two places of its way, over a magnet say.
    SecurityLight {
        min_distance: f64,
        max_distance: f64,
        #[serde(default = "twenty")]
        after: f64,
    },
    /// Once it has moved off, the brake cylinder reaches a pressure.
    Brakes {
        min_pressure: f64,
        #[serde(default = "fast")]
        moving_speed: f64,
    },
    /// The local brake isn't applied on top of the train brake.
    TrainBrakeAlone {
        #[serde(default = "first")]
        min_applications: usize,
        #[serde(default = "creeping")]
        moving_speed: f64,
    },
    /// It makes a stop, the `nth` one, at the right place and time.
    Stops {
        moving_speed: f64,
        stop_speed: f64,
        hold: f64,
        min_distance: Option<f64>,
        max_distance: Option<f64>,
        max_time: Option<f64>,
        #[serde(default = "first")]
        nth: usize,
    },
    /// Once it has stopped it stays there.
    StaysStopped { moving_speed: f64, stop_speed: f64 },
    /// The way it went.
    Distance { min: Option<f64>, max: Option<f64> },
    /// The wheels slip, or lock in a skid.
    Slips { within: Option<f64> },
    /// Once it has stopped it doesn't creep, not even on locked wheels.
    HoldsStill {
        moving_speed: f64,
        stop_speed: f64,
        max_distance: f64,
    },
    /// It moves at the end.
    EndsMoving { min_speed: f64 },
    /// It doesn't come to a stand between two places of its way.
    KeepsMoving {
        moving_speed: f64,
        min_speed: f64,
        until_distance: f64,
        #[serde(default)]
        from_distance: f64,
    },
    /// Standing at a time, it moves off in time and doesn't roll back far.
    StartsAgain {
        after: f64,
        min_speed: f64,
        within: f64,
        max_rollback: Option<f64>,
    },
    /// Once it has stopped the wheels stop slipping in time.
    SlipClears {
        moving_speed: f64,
        stop_speed: f64,
        within: f64,
    },
    /// The traction \[kN\] between two places of its way.
    Traction {
        from_distance: f64,
        to_distance: f64,
        reaches: Option<f64>,
        at_most: Option<f64>,
        at_least: Option<f64>,
    },
    /// The master controller between two places of its way.
    MasterController {
        from_distance: f64,
        to_distance: f64,
        at_most: i32,
    },
    /// The power at the wheels \[kW\].
    TractionPower { max_kw: f64, min_peak_kw: Option<f64> },

    /// A line of the log fits.
    LogContains { pattern: Pattern },
    /// None does, or none before the first line which fits `before`.
    LogLacks {
        pattern: Pattern,
        before: Option<Pattern>,
    },
    /// The bodies of vehicles off the track don't go into each other.
    NoOverlap { max_transient: f64, max_at_rest: f64 },
    /// How the first hit on a buffer stop came out.
    Bufferstop {
        vehicle: Option<String>,
        track: Option<String>,
        outcome: Option<String>,
        min_speed: Option<f64>,
        max_speed: Option<f64>,
        min_deformed: Option<f64>,
        max_deformed: Option<f64>,
        min_slid: Option<f64>,
        max_slid: Option<f64>,
        min_crushed: Option<f64>,
        max_crushed: Option<f64>,
        max_peak: Option<f64>,
    },

    /// A vehicle leaves the track and comes to rest off it.
    LeavesTrack {
        vehicle: String,
        cause: Option<String>,
        min_offset: Option<f64>,
        max_offset: Option<f64>,
        min_distance: Option<f64>,
        max_distance: Option<f64>,
        lying: Option<bool>,
    },
    /// It derails near a place, x and z of the scenery.
    DerailsAt {
        vehicle: String,
        point: [f64; 2],
        max_distance: f64,
    },
    /// The vehicles of a train, front to back and parted by commas, come to rest folded up.
    ConsistFolds {
        vehicles: String,
        min_bend: f64,
        #[serde(default = "first")]
        min_folds: usize,
        #[serde(default)]
        alternate: bool,
        #[serde(default)]
        both_sides: bool,
    },
    /// Two vehicles couple and stay so.
    Couples { vehicle: String, other: String },
    /// Two coupled vehicles come apart.
    Parts {
        vehicle: String,
        other: String,
        before: Option<f64>,
    },
    /// A vehicle gets a driver and keeps him.
    DriverChanges {
        vehicle: String,
        to: WantedDriver,
        #[serde(default)]
        after: f64,
        before: Option<f64>,
    },
    /// A vehicle loses its driver on the way, stops in time and stays there.
    StopsDriverless {
        vehicle: String,
        min_speed: f64,
        within: f64,
        #[serde(default = "still")]
        stop_speed: f64,
        #[serde(default = "metre")]
        max_creep: f64,
        #[serde(default = "minute")]
        hold: f64,
        min_deceleration: Option<f64>,
        max_deceleration: Option<f64>,
    },
    /// A vehicle runs with one end leading.
    Moves {
        vehicle: String,
        min_speed: f64,
        #[serde(default)]
        direction: Direction,
    },
    /// The vehicles whose names begin so keep to the rails, and coupled ones to one way.
    OnTrack {
        vehicles: String,
        #[serde(default = "off_line")]
        max_offset: f64,
        #[serde(default = "detour")]
        max_detour: f64,
        exclude: Option<String>,
    },
    /// A vehicle is never farther from where it was before than its speed takes it \[m\].
    NoJumps {
        vehicle: String,
        #[serde(default = "five")]
        max_jump: f64,
    },
}

impl Check {
    /// Its name in the case files.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Starts { .. } => "starts",
            Self::MaxSpeed { .. } => "max_speed",
            Self::SecurityLight { .. } => "security_light",
            Self::Brakes { .. } => "brakes",
            Self::TrainBrakeAlone { .. } => "train_brake_alone",
            Self::Stops { .. } => "stops",
            Self::StaysStopped { .. } => "stays_stopped",
            Self::Distance { .. } => "distance",
            Self::Slips { .. } => "slips",
            Self::HoldsStill { .. } => "holds_still",
            Self::EndsMoving { .. } => "ends_moving",
            Self::KeepsMoving { .. } => "keeps_moving",
            Self::StartsAgain { .. } => "starts_again",
            Self::SlipClears { .. } => "slip_clears",
            Self::Traction { .. } => "traction",
            Self::MasterController { .. } => "master_controller",
            Self::TractionPower { .. } => "traction_power",
            Self::LogContains { .. } => "log_contains",
            Self::LogLacks { .. } => "log_lacks",
            Self::NoOverlap { .. } => "no_overlap",
            Self::Bufferstop { .. } => "bufferstop",
            Self::LeavesTrack { .. } => "leaves_track",
            Self::DerailsAt { .. } => "derails_at",
            Self::ConsistFolds { .. } => "consist_folds",
            Self::Couples { .. } => "couples",
            Self::Parts { .. } => "parts",
            Self::DriverChanges { .. } => "driver_changes",
            Self::StopsDriverless { .. } => "stops_driverless",
            Self::Moves { .. } => "moves",
            Self::OnTrack { .. } => "on_track",
            Self::NoJumps { .. } => "no_jumps",
        }
    }

    /// It looks at the log of the program and at nothing else.
    pub fn needs_only_log(&self) -> bool {
        matches!(
            self,
            Self::LogContains { .. }
                | Self::LogLacks { .. }
                | Self::NoOverlap { .. }
                | Self::Bufferstop { .. }
        )
    }

    /// Looks at what a run left behind. `vehicle` is the name of the one under test.
    pub fn judge(&self, evidence: &Evidence<'_>, vehicle: &str) -> Finding {
        let missing = |what: &str| (false, what.to_owned());
        let (passed, detail) = if self.needs_only_log() {
            // without a log a check of it proves nothing: that nothing is in it would hold
            if evidence.log.trim().is_empty() {
                missing("the log is missing or empty")
            } else {
                log::judge(self, evidence.log)
            }
        } else if let Some(found) = rows::judge(self, evidence.rows) {
            found
        } else if let Some(black_box) = evidence.black_box {
            recorded::judge(self, black_box, vehicle)
        } else {
            missing("the run left no black box")
        };
        Finding {
            check: self.name(),
            passed,
            detail,
        }
    }
}
