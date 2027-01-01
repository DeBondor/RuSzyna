// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/blackbox.h (ai_reference, station_event, signal_passing), simulation/blackboxrecorder.h
//! What the drivers tell the rest of the simulation: for the black box, the sounds, the panels and the log.

use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, TrackId, VehicleId};
use rsz_physics::types::Horns;
use rsz_vehicle::destination::Announcement;
use serde::{Deserialize, Serialize};

use crate::scene::SignId;

/// Something a driver told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Telling {
    /// The vehicle he sits in.
    pub by: VehicleId,
    /// What.
    pub what: Told,
}

/// How a train passed a station, or stopped at it (`station_kinds`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StationVisit {
    /// It stands at its stop.
    Stopped,
    /// It passed a station it doesn't stop at.
    Passed,
    /// It left the stop behind before its time, or never stopped.
    Missed,
    /// It may leave.
    Ready,
}

/// A train at a station of its timetable (`station_event`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    /// What it does there.
    pub kind: StationVisit,
    /// The row of the timetable, from 1.
    pub row: usize,
    /// The name of the station.
    pub station: String,
    /// Where the stop point is.
    pub position: DVec3,
    /// How far the head is before the stop point \[m\], under 0 past it.
    pub distance: f64,
    /// How far before it the head is to stop \[m\].
    pub stop_at: f64,
    /// The length of the train \[m\].
    pub train_length: f64,
    /// The second number of the stop point: the length of the platform, under 0 for a board for short trains.
    pub platform: f64,
    /// The arrival by the timetable, minutes from midnight.
    pub arrival: Option<f64>,
    /// The departure.
    pub departure: Option<f64>,
}

/// A signal passed (`signal_passing`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignalPassed {
    /// The event of the signal.
    pub event: SignId,
    /// The two speeds it showed as the train came to it \[km/h\], -1 none.
    pub speeds: [f64; 2],
    /// The speed of the train \[km/h\].
    pub train_speed: f64,
    /// How far behind it the head is by now \[m\].
    pub overrun: f64,
    /// A signal for shunting.
    pub shunting: bool,
    /// It showed stop to this train.
    pub at_stop: bool,
    /// The stop of an automatic block signal, which may be passed slowly.
    pub automatic_block: bool,
}

/// What the computer would do now, for the black box and the panels (`ai_reference`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    /// The speed it would hold \[km/h\].
    pub target: f64,
    /// The next change of the limit it sees: the speed \[km/h\] and how far it is \[m\].
    pub next_limit: Option<(f64, f64)>,
    /// The acceleration it would ask for \[m/s2\].
    pub acceleration: f64,
    /// The way to stop \[m\].
    pub braking_distance: f64,
    /// The highest speed by the timetable \[km/h\].
    pub timetable_speed: Option<f64>,
    /// The highest speed of the track \[km/h\], -1 none.
    pub track_speed: f64,
}

/// A thing told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Told {
    /// The driver became the computer, or a person.
    DriverChanged {
        /// The computer drives now.
        computer: bool,
    },
    /// The train passed a signal.
    SignalPassed(SignalPassed),
    /// The train passed a signal at stop, which it may not: a fault of a person, or of the drive (`signal_passed_at_danger`).
    PassedAtDanger(SignId),
    /// The train is at a station, or passed it.
    Station(Visit),
    /// The scenery asked for the horn.
    HornRequested {
        /// For how long \[s\].
        time: f64,
        /// Which horns.
        horns: Horns,
        /// Where.
        position: DVec3,
    },
    /// The conductor gives the signal to go.
    DepartureCall {
        /// The name of the timetable whose recording it is.
        timetable: String,
        /// The radio channel, if by radio.
        channel: Option<i32>,
        /// Where he stands beside the train by the vehicle of the driver \[m\], if not by radio.
        place: Option<DVec3>,
        /// The person who gives it, if it isn't the conductor of the scenery. Without a recording it is a whistle.
        person: Option<PlayerId>,
    },
    /// Something is said to the passengers in all vehicles of the train.
    Announcement {
        /// What.
        what: Announcement,
        /// The station named with it, without the marks of its letters: the stop, or the last station.
        station: String,
        /// For what is said after [`Announcement::Next`]: the last station.
        destination: String,
    },
    /// Vehicles go somewhere else now, for their signs.
    Destination {
        /// Which ones; none, the whole train.
        vehicles: Option<Vec<VehicleId>>,
        /// The station.
        station: String,
        /// The number of the train.
        train: String,
    },
    /// The timetable is over: the signs of the train which shine go dark.
    DestinationOver,
    /// The radio-stop was received in a vehicle a person drives.
    RadioStop,
    /// A timetable couldn't be read.
    TimetableUnreadable {
        /// Its name.
        name: String,
        /// Why, by the number of the original.
        code: i32,
    },
    /// There was no room for an order: it is dropped.
    OrderDropped(crate::orders::Orders),
    /// His orders are others now, for the log.
    OrdersChanged {
        /// What changed them, by the name in the original.
        why: String,
    },
    /// The brakes of the standing train stopped charging before they were charged: it starts all the same.
    BrakesNotCharged {
        /// The pressure they got to \[bar\].
        level: f64,
        /// What they were to charge to \[bar\].
        reference: f64,
    },
    /// The vehicle stands with its pantographs up and has no voltage.
    PowerStall {
        /// There is a wire over it, but a dead one.
        wire: bool,
    },
    /// He uncoupled the vehicles he was to leave.
    Uncoupled,
    /// A switch on his way was thrown: he looks for the way behind it anew.
    SwitchThrown(TrackId),
    /// Looking ahead he came to a track; only with [`crate::scene::Settings::tells_route`].
    Traced(TrackId),
    /// A line for the physics log of the vehicle.
    PhysicsLog(String),
}
