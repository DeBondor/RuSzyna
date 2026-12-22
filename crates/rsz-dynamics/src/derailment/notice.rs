// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/derailment.cpp
//! What the scenery and the test mode are told of a derailment.

use serde::{Deserialize, Serialize};

/// What put a vehicle off the rails, by any model of the derailment and of the collisions.
///
/// The codes are public: the memory cell `__simulation.derailment` holds them in its value 2, and the black box in its
/// derailment records; 1 to 5 are the causes of the motion off the track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Reason {
    None = 0,
    /// The flange climbed the rail.
    FlangeClimb = 1,
    /// It overturned in a curve.
    Overturned = 2,
    /// It ran off the end of the track.
    EndOfTrack = 3,
    /// The coupling of a vehicle off the track pulled it off.
    PulledOff = 4,
    /// The legacy derailment in a collision.
    Collision = 5,
    /// It left the rails on a buckled track.
    Buckle = 6,
    /// It climbed onto the vehicle it hit.
    Overriding = 7,
    /// The force pressing its ends pushed it off the track.
    PushedOff = 8,
    /// The legacy draw: too fast in a curve.
    Overspeed = 9,
    /// The gauge of the track doesn't fit the vehicle.
    TrackGauge = 10,
    /// A track of another kind than the vehicle.
    TrackType = 11,
    /// It trailed through a switch with a movable nose set the other way.
    TrailedSwitch = 12,
    /// Something else derailed it: a SetDamage command of a scenery.
    #[default]
    Other = 13,
    /// It ran through a switch set the other way too fast.
    RunThrough = 14,
    /// Running onto a switch run through before from its points it ran forked on the loose blades.
    SplitSwitch = 15,
    /// Hit on the rails by the side or the corner of a vehicle on another track.
    FlankCollision = 16,
    /// A road vehicle wrecked in a road collision.
    RoadCollision = 17,
}

impl Reason {
    /// All of them, by their codes.
    pub const ALL: [Self; 18] = [
        Reason::None,
        Reason::FlangeClimb,
        Reason::Overturned,
        Reason::EndOfTrack,
        Reason::PulledOff,
        Reason::Collision,
        Reason::Buckle,
        Reason::Overriding,
        Reason::PushedOff,
        Reason::Overspeed,
        Reason::TrackGauge,
        Reason::TrackType,
        Reason::TrailedSwitch,
        Reason::Other,
        Reason::RunThrough,
        Reason::SplitSwitch,
        Reason::FlankCollision,
        Reason::RoadCollision,
    ];

    /// The public code.
    pub fn code(self) -> u8 {
        self as u8
    }

    /// The reason of the public code.
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(usize::from(code)).copied()
    }

    /// The name of the cause in the log and the memory cell, e.g. "end_of_track".
    pub fn name(self) -> &'static str {
        match self {
            Reason::None => "none",
            Reason::FlangeClimb => "flange_climb",
            Reason::Overturned => "overturned",
            Reason::EndOfTrack => "end_of_track",
            Reason::PulledOff => "pulled_off",
            Reason::Collision => "collision",
            Reason::Buckle => "buckle",
            Reason::Overriding => "overriding",
            Reason::PushedOff => "pushed_off",
            Reason::Overspeed => "overspeed",
            Reason::TrackGauge => "track_gauge",
            Reason::TrackType => "track_type",
            Reason::TrailedSwitch => "trailed_switch",
            Reason::Other => "other",
            Reason::RunThrough => "run_through",
            Reason::SplitSwitch => "split_switch",
            Reason::FlankCollision => "flank_collision",
            Reason::RoadCollision => "road_collision",
        }
    }
}

/// A vehicle derailed: what the scenery (the memory cell and the events of `__simulation.derailment`) and the test mode are
/// told, once each time it leaves the rails.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// Name of the vehicle.
    pub vehicle: String,
    pub reason: Reason,
    /// Name of the track it derailed on, empty for a track without one.
    pub track: String,
    /// As it derailed, km/h.
    pub velocity: f64,
}

impl Notice {
    /// The text of the memory cell `__simulation.derailment`, and of `<vehicle>:derailed`: `<vehicle> <cause> <track>`,
    /// "none" for a track without a name.
    pub fn cell_text(&self) -> String {
        let track = if self.track.is_empty() {
            "none"
        } else {
            &self.track
        };
        format!("{} {} {track}", self.vehicle, self.reason.name())
    }

    /// For the log and the verdict of a test: `<vehicle> derailed (<cause>) on track <track> at <speed> km/h`.
    pub fn describe(&self) -> String {
        let place = if self.track.is_empty() {
            "on a track without a name".to_owned()
        } else {
            format!("on track {}", self.track)
        };
        format!(
            "{} derailed ({}) {place} at {:.0} km/h",
            self.vehicle,
            self.reason.name(),
            self.velocity.abs()
        )
    }
}

/// The name of the memory cell and of the event of the derailment of that one vehicle: `<vehicle>:derailed`.
pub fn derailed_name(vehicle: &str) -> String {
    format!("{vehicle}:derailed")
}
